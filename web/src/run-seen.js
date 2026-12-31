// @ts-check
/**
 * Telling the server that a member saw how their run stands. The window of an item shows the run it was
 * opened at, or the last one of the item in sight; the earlier ones are folded and count as not seen. A
 * page nobody can see shows nothing. How a run stands is told once: again only when no answer came, or
 * it was refused before anybody looked at it, with the next read.
 */

import { marksPath } from './run-marks.js';
import { isUnheard } from './server-door.js';

/**
 * The run a window shows; `null` before its item is read, and where the item has no such run.
 * @param {Pick<import('./kanban-state.js').Opened, 'item' | 'part'>} opened
 * @returns {import('./kanban-item.js').Run | null}
 */
function runShown({ item, part }) {
  const runs = item?.runs ?? [];
  return (part === null ? runs[0] : runs.find(({ run }) => run === part.run)) ?? null;
}

/**
 * @param {object} deps
 * @param {import('./kanban-gateway.js').KanbanGateway['send']} deps.send
 * @param {() => boolean} deps.hidden whether nobody can see the page
 * @param {() => void} deps.onSignedOut
 */
export function createSeen({ send, hidden, onSignedOut }) {
  /** How each run stood when the server was told of it. @type {Map<string, number>} */
  const told = new Map();
  return {
    /**
     * Tells what the open window shows, unless that is told already or is nothing new to the viewer.
     * @param {Pick<import('./kanban-state.js').KanbanState, 'opened' | 'board'>} state
     */
    look({ opened, board }) {
      const shown = opened === null || board?.writable !== true || hidden() ? null : runShown(opened);
      if (shown === null || shown.marks?.isNew !== true || told.get(shown.run) === shown.marks.turned) {
        return;
      }
      const { run, marks: { turned } } = shown;
      told.set(run, turned);
      send({ method: 'PUT', path: `${marksPath(run)}/seen`, body: { turned } }).then((answer) => {
        if (answer.kind === 'signed-out') {
          onSignedOut();
          return;
        }
        const isUntold = answer.kind === 'unknown' || isUnheard(answer);
        if (isUntold && told.get(run) === turned) {
          told.delete(run);
        }
      }, (error) => console.error('yw: a run could not be marked as seen', error));
    },
  };
}
