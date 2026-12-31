// @ts-check
/**
 * Deleting what a run that is over left on its machine: what goes with it and what stays, the second word it
 * takes to lose commits that are nowhere else, and how it goes. The machine is asked again only while it says
 * that it is at it; after anything else the person asks again.
 */

import { createAskDesk } from './kanban-ask-desk.js';
import { LISTEN } from './kanban-control.js';
import { named } from './kanban-machine-view.js';
import { SESSION_OVER } from './kanban-machine.js';
import { SESSION_ENDED } from './kanban-outcomes.js';
import { OLDER_YW } from './kanban-run-ask.js';
import { tr, trCount } from './translate.js';

/** @typedef {import('./kanban-machine-answer.js').Deletion} Deletion */
/** @typedef {import('./kanban-machine.js').Problem} Problem */
/** @typedef {import('./kanban-ask-desk.js').Told<Deletion>} DeletionTold */

/** How long after an answer a machine that is at it is asked again, in milliseconds. */
const SOON_MS = 1000;

/**
 * The run whose work is to go. Its local branch goes with that work, but for that of a pull request which was
 * there and the run went on in; of some runs that is not known here.
 * @typedef {{ run: string, name: string, host: string | null, branch: 'goes' | 'stays' | 'unknown' }} Doomed
 */

/**
 * Whether the local branch of a run goes with its work, by what the run was started with, `null` where that is
 * not told.
 * @param {import('./kanban-began.js').Began | null} began
 * @returns {Doomed['branch']}
 */
export function branchOf(began) {
  if (began === null) {
    return 'unknown';
  }
  return began.from?.kind === 'pull' && began.from.way === 'go_on' ? 'stays' : 'goes';
}

/** What goes, by what becomes of the branch. @type {Readonly<Record<Doomed['branch'], (host: string) => string>>} */
const GOES = Object.freeze({
  goes: (host) => tr('This deletes on {host} its working trees, what its programs printed, and its local branch.', { host }),
  stays: (host) => tr('This deletes on {host} its working trees and what its programs printed. Its branch stays: it is that of the pull request the run went on in.', { host }),
  unknown: (host) => tr('This deletes on {host} its working trees, what its programs printed, and its local branch, unless the run went on in a pull request that was there: that branch stays.', { host }),
});

/** What is said after a problem that asking again may settle. */
const GOES_ON = tr('If you ask again, it goes on with what is left.');

/** @type {Readonly<Record<Problem, (host: string, says: string | null) => string>>} */
const PROBLEMS = Object.freeze({
  nobody: (host) => tr('Nothing listens in the run’s checkout on {host}, so it cannot be asked from here.', { host }),
  silent: (host) => `${tr('Nothing came from {host} in time, and it may have begun.', { host })} ${GOES_ON}`,
  missing: () => tr('The server has no such run of yours.'),
  busy: () => tr('The server was busy with another change. Ask again.'),
  unsent: () => tr('Nothing was asked: there was no connection. Ask again.'),
  refused: (host, says) => says ?? tr('The server does not ask {host} for this now.', { host }),
  failed: () => `${tr('The server did not answer, and the machine may have begun.')} ${GOES_ON}`,
  'signed-out': () => tr('Your session ended, so nothing was asked.'),
  'cut-off': (host) => `${tr('Your session ended before {host} answered, and it may have begun.', { host })} ${GOES_ON}`,
  'given-up': (host) => `${tr('This page was hidden before {host} answered, and it may have begun.', { host })} ${GOES_ON}`,
});

/**
 * What is said in place of that once the machine said that it is at it, which a problem of the server or of the
 * session does not end.
 * @type {Readonly<Partial<Record<Problem, (host: string) => string>>>}
 */
const WHILE_AT_IT = Object.freeze({
  busy: (host) => tr('The server was busy with another change. What {host} began goes on there. Ask again to see how far it is.', { host }),
  unsent: (host) => tr('There was no connection. What {host} began goes on there. Ask again to see how far it is.', { host }),
  'signed-out': (host) => `${SESSION_ENDED} ${tr('What {host} began goes on there.', { host })}`,
  'cut-off': (host) => `${SESSION_ENDED} ${tr('What {host} began goes on there.', { host })}`,
});

/**
 * What the dialog says: what goes, what came of the last ask, whether the person has to sign in before the
 * next, why nothing can be asked now, the words of its button, the commits that would be lost, and what to run
 * on the machine instead.
 * @typedef {object} DeletionWords
 * @property {string} goes
 * @property {string | null} note
 * @property {boolean} signsIn
 * @property {string | null} stops
 * @property {string} send
 * @property {readonly import('./kanban-machine-answer.js').LostCommit[]} commits
 * @property {string | null} more how many of them are not named
 * @property {readonly { words: string, command: string }[]} ways
 */

/** Of what the machine said, the commits that only a second word gives up. @param {DeletionTold} told */
const lostIn = ({ answer }) => (answer?.standing === 'only_here' ? answer : null);

/** Why nothing can be asked now. @param {string} host @param {DeletionTold} told */
function stopsNow(host, { run, status, answer }) {
  if (run === null) {
    return null;
  }
  if (status === 'reading') {
    return tr('Asking {host}…', { host });
  }
  return status === 'shown' && answer?.standing === 'deleting' ? tr('Deleting it on {host}. It goes on there if you close this.', { host }) : null;
}

/**
 * What came of the last ask, apart from what is under way.
 * @param {string} host
 * @param {DeletionTold} told
 */
function noteOf(host, { run, status, says, answer }) {
  if (run === null || status === 'reading') {
    return null;
  }
  if (status !== 'shown') {
    const goesOn = answer?.standing === 'deleting' ? WHILE_AT_IT[status] : undefined;
    return goesOn?.(host) ?? PROBLEMS[status](host, says);
  }
  return answer?.standing === 'kept' ? tr('Its work was not deleted. {why}', { why: answer.why }) : null;
}

/**
 * @param {Doomed} of
 * @param {DeletionTold} told
 * @returns {DeletionWords}
 */
export function deletionWords({ run, host, branch }, told) {
  const on = named(host);
  const { status } = told;
  const lost = lostIn(told);
  const count = lost === null ? 0 : lost.commits.length + lost.more;
  const agreed = lost === null ? '' : ` --with-commits ${lost.tip}`;
  return {
    goes: GOES[branch](on),
    note: noteOf(on, told),
    signsIn: status !== 'reading' && status !== 'shown' && SESSION_OVER.has(status),
    stops: stopsNow(on, told),
    send: count === 0 ? tr('Delete its work') : trCount('Delete this commit too', 'Delete these {count} commits too', count),
    commits: lost?.commits ?? [],
    more: lost === null || lost.more === 0 ? null : tr('and {more} more', { more: lost.more }),
    ways: told.run === null || status !== 'nobody'
      ? []
      : [
        { words: tr('To ask it from here, run there:'), command: LISTEN },
        { words: `${tr('Or do it there yourself.')} ${OLDER_YW}:`, command: `yw run delete ${run}${agreed}` },
      ],
  };
}

/**
 * @template H
 * @param {import('./kanban-ask-desk.js').AskDeps<H> & { onChange: () => void, say: (words: string) => void }} deps
 */
export function createDeletion({ onChange, say, ...deps }) {
  /** @type {Doomed | null} */
  let of = null;
  /** The commit up to which the person agreed to lose what is nowhere else. @type {string | null} */
  let agreed = null;

  const close = () => {
    of = null;
    agreed = null;
    desk.leave();
    onChange();
  };

  const desk = createAskDesk(deps, {
    wanted: () => (agreed === null ? { want: 'delete_work' } : { want: 'delete_work', loses: agreed }),
    read: (answer) => (answer.kind === 'deletion' ? answer.deletion : null),
    again: ({ standing }) => (standing === 'deleting' ? SOON_MS : null),
    once: true,
    onChange: () => {
      const { status, answer } = desk.known();
      if (of !== null && status === 'shown' && answer?.standing === 'deleted') {
        const { name } = of;
        close();
        say(tr('The work of {name} is deleted.', { name }));
        return;
      }
      onChange();
    },
  });

  return {
    known: () => ({ of, told: desk.known() }),

    /** Opens the dialog about a run. @param {Doomed} doomed */
    open(doomed) {
      close();
      of = doomed;
      onChange();
    },

    /** Has the work deleted, with the commits that the dialog names now. */
    send() {
      if (of === null || deletionWords(of, desk.known()).stops !== null) {
        return;
      }
      const { answer } = desk.known();
      if (answer?.standing === 'only_here') {
        agreed = answer.tip;
      } else if (answer?.standing === 'kept') {
        agreed = null;
      }
      desk.look(of.run);
    },

    /** Closes the dialog and asks nothing more; what the machine began goes on there. */
    close,
  };
}
