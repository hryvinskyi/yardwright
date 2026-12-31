// @ts-check
/**
 * What a member does with their own runs from the list: a name, a pin, the archive. One change of a run is on
 * its way at a time. How each ended is said, and the list is read again.
 */

import { SESSION_ENDED, refusalText } from './kanban-outcomes.js';
import { titleOf } from './run-list.js';
import { marksPath, nameSaid } from './run-marks.js';
import { tr } from './translate.js';

/** @typedef {import('./run-list.js').ListedRun} ListedRun */
/** @typedef {import('./kanban-gateway.js').ChangeOutcome} ChangeOutcome */

/** What a person reads when a change got no answer. */
const UNHEARD = tr('No answer came. The list shows how it stands now.');

/**
 * What the viewer changes of what they keep of a run.
 * @typedef {{ name: string } | { pinned: boolean } | { archived: boolean }} MarksChange
 */

/**
 * The form of a run's name, and why the last one was refused.
 * @typedef {{ run: string, title: string, name: string | null, sending: boolean, why: string }} Naming
 */

/** What the page says once a change is made. @param {MarksChange} change @param {string} title @returns {string} */
function saidOf(change, title) {
  if ('name' in change) {
    return nameSaid(change.name);
  }
  if ('pinned' in change) {
    return change.pinned ? tr('“{title}” stays at the top.', { title }) : tr('“{title}” is not pinned any more.', { title });
  }
  return change.archived ? tr('“{title}” is in the archive.', { title }) : tr('“{title}” is out of the archive.', { title });
}

/**
 * @param {object} deps
 * @param {import('./kanban-gateway.js').KanbanGateway['send']} deps.send
 * @param {{ now: () => Naming | null, set: (naming: Naming | null) => void }} deps.form the form that is open
 * @param {(words: string) => void} deps.say
 * @param {() => Promise<void>} deps.read reads the list again
 * @param {() => void} deps.onSignedOut
 * @param {(error: unknown) => void} deps.onError
 */
export function createRunChanges({ send, form, say, read, onSignedOut, onError }) {
  /** The runs with a change on its way. @type {Set<string>} */
  const changing = new Set();

  /**
   * Changes what the viewer keeps of a run, unless a change of it is on its way.
   * @param {string} run
   * @param {MarksChange} change
   * @returns {Promise<ChangeOutcome | null>}
   */
  const changed = async (run, change) => {
    if (changing.has(run)) {
      return null;
    }
    changing.add(run);
    try {
      const answer = await send({ method: 'PATCH', path: marksPath(run), body: change });
      if (answer.kind === 'signed-out') {
        onSignedOut();
      }
      return answer;
    } finally {
      changing.delete(run);
    }
  };

  /** @param {ListedRun} listed @param {Exclude<MarksChange, { name: string }>} marks */
  const mark = async (listed, marks) => {
    const answer = await changed(listed.run, marks);
    if (answer === null || answer.kind === 'signed-out') {
      return;
    }
    say(answer.kind === 'ok' ? saidOf(marks, titleOf(listed)) : answer.kind === 'refused' ? refusalText(answer) : UNHEARD);
    await read();
  };

  /** @param {Naming} asked @param {string} name */
  const rename = async (asked, name) => {
    const sent = { ...asked, sending: true, why: '' };
    form.set(sent);
    const answer = await changed(sent.run, { name });
    // Another form can be open by then, also of the same run.
    const isOpen = form.now() === sent;
    if (answer?.kind === 'ok') {
      if (isOpen) {
        form.set(null);
      }
      say(saidOf({ name }, ''));
      await read();
      return;
    }
    const why = answer === null
      ? tr('Another change of this run is on its way. Try again.')
      : answer.kind === 'signed-out' ? SESSION_ENDED : answer.kind === 'refused' ? refusalText(answer) : UNHEARD;
    if (isOpen) {
      form.set({ ...sent, sending: false, why });
    } else if (answer?.kind !== 'signed-out') {
      say(why);
    }
    if (answer?.kind === 'unknown') {
      await read();
    }
  };

  return {
    /**
     * Pins a run or puts it into the archive, or takes that back.
     * @param {ListedRun} listed
     * @param {Exclude<MarksChange, { name: string }>} marks
     */
    mark(listed, marks) {
      mark(listed, marks).catch(onError);
    },

    /** Asks for the name of a run; `null` asks no more. @param {ListedRun | null} listed */
    askName(listed) {
      form.set(listed === null ? null : { run: listed.run, title: titleOf(listed), name: listed.name, sending: false, why: '' });
    },

    /** Gives the run that was asked about its name; `''` takes it away. @param {string} name */
    rename(name) {
      const asked = form.now();
      if (asked !== null && !asked.sending) {
        rename(asked, name).catch(onError);
      }
    },
  };
}
