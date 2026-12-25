// @ts-check
/**
 * How the requests of the board's forms go: what was typed and is not made yet, whether a request is
 * on its way, and why it was refused. All of it belongs to the request and not to the form that sent
 * it, so a form that is closed and opened again is told how the request goes. While a request is on
 * its way its forms are locked, so what was kept is what was sent, and is forgotten once it is made.
 */

import { askedAbout, refusalText, saidOf, similarIn, unansweredText } from './kanban-outcomes.js';
import { changeOf } from './kanban-requests.js';

/** @typedef {import('./kanban-requests.js').Ask} Ask */
/** @typedef {import('./kanban-filled.js').Entries} Entries */
/** @typedef {import('./kanban-requests.js').Similar} Similar */

/** What a person reads when a form would change nothing. */
const UNCHANGED = 'Nothing is changed yet.';

/** What a person reads when the page itself failed. */
const BROKEN = 'Something went wrong here. Reload the page and look at the board.';

/** Why a request was refused, and the similar items to answer about. @typedef {{ why: string, similar: readonly Similar[] }} Refusal */

/**
 * How a request about an item goes.
 * @typedef {object} Progress
 * @property {boolean} sending whether it is on its way, or made and not read back yet
 * @property {Refusal | null} refusal why it was refused the last time
 * @property {number} done how many were made since the page was opened
 */

/**
 * What sending a filled form came to: made, with what the server answered, or refused.
 * @typedef {{ kind: 'done', body: unknown } | { kind: 'refused' } & Refusal} Sent
 */

/**
 * @typedef {object} SendingDeps
 * @property {(change: import('./kanban-gateway.js').Change) => Promise<import('./kanban-gateway.js').ChangeOutcome>} deliver
 * @property {(ask: Ask) => Promise<void>} readBack reads the board again, and whatever else shows what
 *   the request did
 * @property {() => import('./kanban-outcomes.js').NameOf} namesNow the names items go by at this moment: a
 *   change can take one off the board before its answer comes
 * @property {(words: string) => void} say
 * @property {() => void} redraw
 * @property {() => void} onSignedOut
 */

/** @type {Progress} */
const UNSENT = Object.freeze({ sending: false, refusal: null, done: 0 });

/**
 * The requests that are about what was picked with them: one hold of an item, one run of it, one
 * request to a machine, the item it is taken out of, one thing it waits for, one link, one pull request,
 * one comment or a reaction to it, whom a message goes to, or what a new item is started from.
 * @type {ReadonlySet<Ask>}
 */
const OF_PICK = new Set(/** @type {const} */ ([
  'new', 'lift', 'stop', 'resume', 'withdraw', 'apart', 'wait-no-more', 'unlink', 'drop-pr', 'write', 'edit-note', 'delete-note', 'react',
]));

/**
 * The requests that are refused because the comment they are about is another by now, or gone: what
 * the window shows is read again then.
 * @type {ReadonlySet<Ask>}
 */
const OF_COMMENT = new Set(/** @type {const} */ (['edit-note', 'delete-note', 'react']));

/**
 * The request a form is about. Each hold of an item is lifted by a request of its own, and so are its
 * runs stopped; of any other an item has one at a time, whatever was picked with it.
 * @param {Ask} ask
 * @param {number | null} id the item it is about; none for a new one
 * @param {string} [pick] what was picked with it
 */
const keyOf = (ask, id, pick = '') => `${ask} ${id ?? ''} ${OF_PICK.has(ask) ? pick : ''}`;

/** @param {SendingDeps} deps */
export function createSending({ deliver, readBack, namesNow, say, redraw, onSignedOut }) {
  /** @type {Map<string, Entries>} */
  const drafts = new Map();
  /** @type {Map<string, Progress>} */
  const requests = new Map();

  /** @param {string} key */
  const progressOf = (key) => requests.get(key) ?? UNSENT;

  /** @param {string} key @param {Partial<Progress>} change */
  const go = (key, change) => {
    requests.set(key, { ...progressOf(key), ...change });
    redraw();
  };

  /**
   * Refuses a request. The items to answer about go with the text they are about, so none is kept
   * when it was forgotten meanwhile.
   * @param {string} key
   * @param {Refusal} refusal
   * @returns {Sent}
   */
  const refuse = (key, refusal) => {
    go(key, { sending: false, refusal: drafts.has(key) ? refusal : { ...refusal, similar: [] } });
    return { kind: 'refused', ...refusal };
  };

  return {
    /** @param {Ask} ask @param {number | null} id @param {string} [pick] */
    progress: (ask, id, pick) => progressOf(keyOf(ask, id, pick)),

    /**
     * What was typed into a form and is not made yet.
     * @param {Ask} ask
     * @param {number | null} id
     * @param {string} [pick]
     * @returns {Entries}
     */
    draft: (ask, id, pick) => drafts.get(keyOf(ask, id, pick)) ?? [],

    /**
     * Keeps what is typed into a form until it is made.
     * @param {Ask} ask
     * @param {number | null} id
     * @param {Entries} entries
     * @param {string} [pick]
     */
    keep(ask, id, entries, pick) {
      drafts.set(keyOf(ask, id, pick), entries);
    },

    /**
     * Forgets what was typed into a form, and what was refused of it.
     * @param {Ask} ask
     * @param {number | null} id
     * @param {string} [pick]
     */
    forget(ask, id, pick) {
      const key = keyOf(ask, id, pick);
      drafts.delete(key);
      requests.set(key, { ...progressOf(key), refusal: null });
    },

    /**
     * Sends a filled form, and reads the board again once the server made the change.
     * @param {Ask} ask
     * @param {import('./kanban-requests.js').Subject | null} subject the item it is about; none for a new one
     * @param {import('./kanban-filled.js').Filled} filled
     * @param {readonly Similar[]} similar the items it answers about
     * @param {string} [pick] what was picked with it
     * @returns {Promise<Sent>}
     */
    async send(ask, subject, filled, similar, pick) {
      const key = keyOf(ask, subject?.id ?? null, pick);
      const about = subject ?? { id: 0, label: '' };
      const change = changeOf(ask, about, filled, similar);
      if (change === null) {
        return refuse(key, { why: UNCHANGED, similar });
      }
      const nameOf = namesNow();
      go(key, { sending: true });
      try {
        const answer = await deliver(change);
        if (answer.kind === 'signed-out') {
          onSignedOut();
          return refuse(key, { why: 'Your session ended. Sign in again.', similar });
        }
        if (answer.kind === 'refused') {
          if (OF_COMMENT.has(ask)) {
            readBack(ask);
          }
          return refuse(key, { why: refusalText(answer), similar: askedAbout(similar, similarIn(answer.details)) });
        }
        if (answer.kind === 'unknown') {
          readBack(ask);
          return refuse(key, { why: unansweredText(ask), similar });
        }
        say(saidOf(ask, about, answer.body, filled, nameOf));
        await readBack(ask);
        drafts.delete(key);
        go(key, { sending: false, refusal: null, done: progressOf(key).done + 1 });
        return { kind: 'done', body: answer.body };
      } catch (error) {
        refuse(key, { why: BROKEN, similar });
        throw error;
      }
    },
  };
}
