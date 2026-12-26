// @ts-check
/**
 * How the requests of the board's forms go: what was typed and is not made yet, whether a request is
 * on its way, and why it was refused. All of it belongs to the request and not to the form that sent
 * it, so a form that is closed and opened again is told how the request goes. While a request is on
 * its way its forms are locked, so what was kept is what was sent, and is forgotten once it is made.
 * The files chosen in a form go and stay with its text. What makes something new goes under a key: a
 * form sent again as it was goes under the same one, so nothing is made twice when an answer was lost.
 */

import { alsoFilledWith } from './kanban-filled.js';
import { FILE_GONE, askedAbout, createdItem, goneIn, refusalText, saidOf, similarIn, unansweredText } from './kanban-outcomes.js';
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
 * What sending a filled form came to: made, with what the server answered, or refused; `lost` when no
 * answer came, so that it may have been made.
 * @typedef {{ kind: 'done', body: unknown } | { kind: 'refused', lost: boolean } & Refusal} Sent
 */

/**
 * @typedef {object} SendingDeps
 * @property {(change: import('./kanban-gateway.js').Change) => Promise<import('./kanban-gateway.js').ChangeOutcome>} deliver
 * @property {(ask: Ask) => Promise<void>} readBack reads the board again, and whatever else shows what
 *   the request did
 * @property {() => import('./kanban-outcomes.js').NameOf} namesNow the names items go by at this moment: a
 *   change can take one off the board before its answer comes
 * @property {Pick<ReturnType<typeof import('./kanban-uploads.js').createUploads>, 'ofForm' | 'ready' | 'made' | 'gone' | 'forget'>} files
 * @property {() => string} newKey a name nobody else gives to a sending
 * @property {(words: string) => void} say
 * @property {() => void} redraw
 * @property {() => void} onSignedOut
 */

/** @type {Progress} */
const UNSENT = Object.freeze({ sending: false, refusal: null, done: 0 });

/**
 * The requests that are about what was picked with them: one hold of an item, one run of it, one
 * request to a machine, the item it is taken out of, one thing it waits for, one link, one pull request,
 * one comment or a reaction to it, one file, whom a message goes to, which run is told something, or what
 * a new item is started from.
 * @type {ReadonlySet<Ask>}
 */
const OF_PICK = new Set(/** @type {const} */ ([
  'new', 'lift', 'stop', 'resume', 'bring-in-base', 'withdraw', 'apart', 'wait-no-more', 'unlink', 'drop-pr', 'write', 'edit-note', 'delete-note', 'react',
  'remove-file', 'tell', 'untell', 'remark',
]));

/**
 * The requests that are refused because the words they are about, of a comment or to an agent, are
 * others by now, or gone: what the window shows is read again then.
 * @type {ReadonlySet<Ask>}
 */
const OF_WORDS = new Set(/** @type {const} */ (['edit-note', 'delete-note', 'react', 'tell', 'untell', 'remark']));

/**
 * The request a form is about. Each hold of an item is lifted by a request of its own, and so are its
 * runs stopped; of any other an item has one at a time, whatever was picked with it.
 * @param {Ask} ask
 * @param {number | null} id the item it is about; none for a new one
 * @param {string} [pick] what was picked with it
 */
const keyOf = (ask, id, pick = '') => `${ask} ${id ?? ''} ${OF_PICK.has(ask) ? pick : ''}`;

/** @param {SendingDeps} deps */
export function createSending({ deliver, readBack, namesNow, files, newKey, say, redraw, onSignedOut }) {
  /** @type {Map<string, Entries>} */
  const drafts = new Map();
  /** @type {Map<string, Progress>} */
  const requests = new Map();
  /** What each form sent last to make something new, and the key it went under. @type {Map<string, { told: string, key: string }>} */
  const makings = new Map();

  /** @param {string} key */
  const progressOf = (key) => requests.get(key) ?? UNSENT;

  /** @param {string} key @param {Partial<Progress>} change */
  const go = (key, change) => {
    requests.set(key, { ...progressOf(key), ...change });
    redraw();
  };

  /**
   * A change as it goes to the server: what makes something new, under the key of its sending.
   * @param {string} form
   * @param {import('./kanban-requests.js').Change} asked
   * @returns {import('./kanban-gateway.js').Change}
   */
  const underKey = (form, { makes, ...change }) => {
    if (makes === undefined) {
      return change;
    }
    const told = JSON.stringify(change);
    const last = makings.get(form);
    const key = last?.told === told ? last.key : newKey();
    makings.set(form, { told, key });
    return { ...change, body: { ...change.body, key } };
  };

  /**
   * Refuses a request. The items to answer about and the files go with the text they are about, so
   * none is kept when it was forgotten meanwhile.
   * @param {import('./kanban-uploads.js').OfForm} form
   * @param {Refusal} refusal
   * @param {boolean} [lost] whether no answer came
   * @returns {Sent}
   */
  const refuse = (form, refusal, lost = false) => {
    const kept = drafts.has(form.key);
    if (!kept) {
      files.forget(form);
    }
    go(form.key, { sending: false, refusal: kept ? refusal : { ...refusal, similar: [] } });
    return { kind: 'refused', lost, ...refusal };
  };

  return {
    /** @param {Ask} ask @param {number | null} id @param {string} [pick] */
    progress: (ask, id, pick) => progressOf(keyOf(ask, id, pick)),

    /** The files chosen in a form. @param {Ask} ask @param {number | null} id @param {string} [pick] */
    attaching(ask, id, pick) {
      const key = keyOf(ask, id, pick);
      return files.ofForm({ ask, item: id, key }, progressOf(key).sending);
    },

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
     * Forgets what was typed into a form, and what was refused of it. The files of one on its way go
     * where it goes.
     * @param {Ask} ask
     * @param {number | null} id
     * @param {string} [pick]
     */
    forget(ask, id, pick) {
      const key = keyOf(ask, id, pick);
      drafts.delete(key);
      makings.delete(key);
      if (!progressOf(key).sending) {
        files.forget({ ask, item: id, key });
      }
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
      const form = { ask, item: subject?.id ?? null, key };
      if (changeOf(ask, about, filled, similar) === null) {
        return refuse(form, { why: UNCHANGED, similar });
      }
      const nameOf = namesNow();
      go(key, { sending: true });
      try {
        const ready = await files.ready(form);
        const change = 'why' in ready ? null : changeOf(ask, about, alsoFilledWith(filled, ready.entries), similar);
        if (change === null) {
          return refuse(form, { why: 'why' in ready ? ready.why : UNCHANGED, similar });
        }
        const answer = await deliver(underKey(key, change));
        if (answer.kind === 'signed-out') {
          onSignedOut();
          return refuse(form, { why: 'Your session ended. Sign in again.', similar });
        }
        if (answer.kind === 'refused') {
          if (OF_WORDS.has(ask)) {
            readBack(ask);
          }
          if (answer.code === FILE_GONE) {
            files.gone(form, goneIn(answer.details));
          }
          return refuse(form, { why: refusalText(answer), similar: askedAbout(similar, similarIn(answer.details)) });
        }
        if (answer.kind === 'unknown') {
          readBack(ask);
          return refuse(form, { why: unansweredText(ask), similar }, true);
        }
        const { body } = answer;
        say(`${saidOf(ask, about, body, filled, nameOf)}${files.made(form, () => createdItem(body))}`);
        await readBack(ask);
        drafts.delete(key);
        makings.delete(key);
        go(key, { sending: false, refusal: null, done: progressOf(key).done + 1 });
        return { kind: 'done', body: answer.body };
      } catch (error) {
        refuse(form, { why: BROKEN, similar });
        throw error;
      }
    },
  };
}
