// @ts-check
/**
 * The board's door to the server: reads the board, an item's window and the person's saved texts, and
 * sends the changes a person asks for and the files they give.
 */

import { parseCandidateAnswer } from './candidate-answers.js';
import { parsePublished } from './candidate-published.js';
import { parseBoard } from './kanban-cards.js';
import { parseChanges } from './kanban-changes.js';
import { parseReviewers } from './kanban-reviewers.js';
import { parseImpact } from './kanban-impact.js';
import { parseControl } from './kanban-control.js';
import { parseItem } from './kanban-item.js';
import { parseLabels } from './kanban-labels.js';
import { parseAnswer } from './kanban-machine-answer.js';
import { parseStarts } from './kanban-starts.js';
import { parseSteps } from './kanban-steps.js';
import { parseEndAnswer } from './machine-end.js';
import { parseNamed } from './machine-files.js';
import { parseSealedAnswer } from './machine-sealed.js';
import { parseSetupAnswer } from './machine-setup.js';
import { parseMail } from './mail-address.js';
import { listPath, parseRunList } from './run-list.js';
import { parseTexts } from './saved-texts.js';
import { openDoor } from './server-door.js';
import { tr } from './translate.js';

/** How long a file may take, in milliseconds: longer than the server lets one take. */
const FILE_TIMEOUT_MS = 130_000;

/** @template T @typedef {import('./server-door.js').ReadOutcome<T>} ReadOutcome */
/** @typedef {import('./server-door.js').ChangeOutcome} ChangeOutcome */
/** @typedef {import('./server-door.js').Change} Change */

/**
 * @typedef {object} KanbanGateway
 * @property {(signal: AbortSignal) => Promise<ReadOutcome<import('./kanban-cards.js').Board>>} board
 * @property {(id: number, signal: AbortSignal) => Promise<ReadOutcome<import('./kanban-item.js').Item>>} item
 * @property {(whose: import('./kanban-paths.js').RunPart, side: import('./kanban-feed.js').Side, signal: AbortSignal)
 *   => Promise<ReadOutcome<import('./kanban-steps.js').StepPage>>} steps
 * @property {(run: string, signal: AbortSignal) => Promise<ReadOutcome<import('./kanban-changes.js').Changes | null>>} changes
 *   what a run changed; `null` when nothing is kept of it
 * @property {(run: string, signal: AbortSignal) => Promise<ReadOutcome<import('./kanban-reviewers.js').Reviewers>>} reviewers
 *   what the reviewers of a run's pull request said at its lines
 * @property {(item: number, revisions: readonly string[], signal: AbortSignal) => Promise<ReadOutcome<import('./kanban-impact.js').Impact>>} impact
 *   what the branches of an item affect, each at its newest published revision or at the one of `revisions` that is its own
 * @property {(signal: AbortSignal) => Promise<ReadOutcome<import('./kanban-control.js').Control>>} control the
 *   viewer's machines, and what was asked of them
 * @property {(run: string, ask: number, signal: AbortSignal) => Promise<ReadOutcome<import('./kanban-machine-answer.js').MachineAnswer | null>>} answer
 *   what the machine of a run answered to an ask; `null` while it did not
 * @property {(listener: string, ask: number, signal: AbortSignal) => Promise<ReadOutcome<import('./machine-setup.js').SetupAnswer | null>>} setup
 *   what a checkout that listens answered of how its runs work; `null` while it did not
 * @property {(listener: string, ask: number, signal: AbortSignal) => Promise<ReadOutcome<import('./machine-sealed.js').SealedAnswer | null>>} sealed
 *   what it answered to what only it can open; `null` while it did not
 * @property {(listener: string, ask: number, signal: AbortSignal) => Promise<ReadOutcome<'ends' | null>>} ending
 *   that it listens no more, as it was asked to; `null` while it did not say so
 * @property {(listener: string, ask: number, signal: AbortSignal) => Promise<ReadOutcome<import('./candidate-answers.js').CandidateAnswer | null>>} candidates
 *   what a checkout that listens said to what was asked of its candidates; `null` while it did not
 * @property {(candidates: readonly string[], signal: AbortSignal) => Promise<ReadOutcome<readonly string[]>>} published
 *   which of these candidates were published
 * @property {(asks: string, ask: number, signal: AbortSignal) => Promise<ReadOutcome<import('./machine-files.js').Named | null>>} files
 *   the files a machine named to a question of a run or of a checkout, whose questions are at `asks`; `null`
 *   while it did not
 * @property {(listener: string, ask: number, signal: AbortSignal) => Promise<ReadOutcome<import('./kanban-starts.js').Starts | null>>} starts
 *   what a checkout that listens said a run can begin from; `null` while it did not
 * @property {(signal: AbortSignal) => Promise<ReadOutcome<readonly import('./saved-texts.js').SavedText[]>>} savedTexts
 *   the texts the viewer saved for themself
 * @property {(signal: AbortSignal) => Promise<ReadOutcome<readonly import('./kanban-labels.js').ProjectLabel[]>>} labels
 *   those the project keeps
 * @property {(signal: AbortSignal) => Promise<ReadOutcome<import('./mail-address.js').MailAddress>>} mail the viewer's own address
 * @property {(asked: import('./run-list.js').Asked, signal: AbortSignal) => Promise<ReadOutcome<import('./run-list.js').RunList>>} runs
 * @property {(change: Change) => Promise<ChangeOutcome>} send
 * @property {(to: Upload, content: Blob, signal: AbortSignal) => Promise<ChangeOutcome>} upload
 * @property {(href: string, signal: AbortSignal) => Promise<ReadOutcome<string>>} text what a text file holds
 */

/**
 * Where a file goes: the method and the path of the request whose body is what it holds.
 * @typedef {{ method: 'POST' | 'PUT', path: string }} Upload
 */

/** @typedef {import('./server-door.js').DoorOptions & { fileTimeoutMs?: number }} GatewayOptions */

/** @type {ChangeOutcome} */
const UNREADABLE = Object.freeze({
  kind: 'refused', code: 'unreadable', message: tr('It could not be read on this computer. Choose it again.'), details: {},
});

/**
 * @param {GatewayOptions} options
 * @returns {KanbanGateway}
 */
export function kanbanGateway({ fileTimeoutMs = FILE_TIMEOUT_MS, ...door }) {
  const { get, read, ask, send } = openDoor(door);

  return {
    board: (signal) => read('/kanban', parseBoard, signal),
    item: (id, signal) => read(`/kanban/items/${id}`, parseItem, signal),
    steps: ({ run, session, helper }, side, signal) => {
      const asked = { ...side, ...(session === undefined ? {} : { session }), ...(helper === null ? {} : { agent: helper }) };
      const query = new URLSearchParams(Object.entries(asked).map(([name, value]) => [name, String(value)]));
      return read(`/runs/${encodeURIComponent(run)}/steps?${query}`, parseSteps, signal);
    },
    changes: (run, signal) => read(`/runs/${encodeURIComponent(run)}/changes`, parseChanges, signal),
    reviewers: (run, signal) => read(`/runs/${encodeURIComponent(run)}/reviewers`, parseReviewers, signal),
    impact: (item, revisions, signal) => {
      const query = revisions.length === 0 ? '' : `?${new URLSearchParams({ revision: revisions.join(',') })}`;
      return read(`/kanban/items/${item}/impact${query}`, parseImpact, signal);
    },
    control: (signal) => read('/run-control', parseControl, signal),
    answer: (run, ask, signal) => read(`/runs/${encodeURIComponent(run)}/asks/${ask}`, parseAnswer, signal),
    setup: (listener, ask, signal) => read(`/run-listeners/${encodeURIComponent(listener)}/asks/${ask}`, parseSetupAnswer, signal),
    sealed: (listener, ask, signal) => read(`/run-listeners/${encodeURIComponent(listener)}/asks/${ask}`, parseSealedAnswer, signal),
    ending: (listener, ask, signal) => read(`/run-listeners/${encodeURIComponent(listener)}/asks/${ask}`, parseEndAnswer, signal),
    candidates: (listener, ask, signal) => read(`/run-listeners/${encodeURIComponent(listener)}/asks/${ask}`, parseCandidateAnswer, signal),
    published: (candidates, signal) => read(`/candidates/published?${new URLSearchParams({ among: candidates.join(',') })}`, parsePublished, signal),
    files: (asks, ask, signal) => read(`${asks}/${ask}`, parseNamed, signal),
    starts: (listener, ask, signal) => read(`/run-listeners/${encodeURIComponent(listener)}/asks/${ask}`, parseStarts, signal),
    savedTexts: (signal) => read('/texts', parseTexts, signal),
    labels: (signal) => read('/labels', parseLabels, signal),
    mail: (signal) => read('/me/mail', parseMail, signal),
    runs: (asked, signal) => read(listPath(asked), parseRunList, signal),
    send,
    upload: async ({ method, path }, content, signal) => {
      /** @type {ArrayBuffer} */
      let body;
      try {
        body = await content.arrayBuffer();
      } catch {
        return UNREADABLE;
      }
      return ask(path, {
        method,
        type: 'application/octet-stream',
        body,
        signal: AbortSignal.any([signal, AbortSignal.timeout(fileTimeoutMs)]),
      });
    },
    text: (href, signal) => get(href, 'text/plain', (response) => response.text(), signal),
  };
}
