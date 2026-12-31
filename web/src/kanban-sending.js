// @ts-check
/**
 * How the requests of the board's forms go: what was typed and is not made yet, whether a request is
 * on its way, and why it was refused. All of it belongs to the request and not to the form that sent
 * it, so a form that is closed and opened again is told how the request goes. While a request is on
 * its way its forms are locked, so what was kept is what was sent, and is forgotten once it is made.
 * The files chosen in a form go and stay with its text. What makes something new goes under a key: a
 * form sent again as it was goes under the same one, so nothing is made twice when an answer was lost.
 */

import { createDrafts } from './kanban-drafts.js';
import { alsoFilledWith } from './kanban-filled.js';
import { leftText } from './kanban-left-text.js';
import { BROKEN, SESSION_ENDED, askedAbout, createdItem, goneIn, lackingText, refusalText, saidOf, similarIn, unansweredText } from './kanban-outcomes.js';
import { changeOf } from './kanban-requests.js';
import { isUnheard } from './server-door.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-requests.js').Ask} Ask */
/** @typedef {import('./kanban-filled.js').Entries} Entries */
/** @typedef {import('./kanban-requests.js').Similar} Similar */

/** What a person reads when a form would change nothing. */
const UNCHANGED = tr('Nothing is changed yet.');

/**
 * Why a request was refused, and the similar items to answer about. `lacking` are the files it named that
 * neither the server nor the page has any more, by the names the server knew them by. `field` is the one that
 * the server did not take, by its name in the request.
 * @typedef {{ why: string, similar: readonly Similar[], lacking?: readonly string[], field?: string }} Refusal
 */

/**
 * How a request about an item goes.
 * @typedef {object} Progress
 * @property {boolean} sending whether it is on its way, or made and not read back yet
 * @property {Refusal | null} refusal why it was refused the last time
 * @property {number} done how many were made since the page was opened
 */

/**
 * How a request ended that was not made: `refused` by the server, `lost` when no answer came, so that it may
 * have been made, or `unsent` when the server never looked at it, which tells nothing of an earlier sending.
 * @typedef {'refused' | 'lost' | 'unsent'} End
 */

/**
 * What sending a filled form came to: made, with what the server answered, or not.
 * @typedef {{ kind: 'done', body: unknown } | { kind: 'refused', end: End } & Refusal} Sent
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
 * @property {() => import('./tab-keep.js').Texts} storage where the tab keeps things
 * @property {(words: string) => void} say
 * @property {() => void} redraw
 * @property {() => void} onSignedOut
 */

/** @type {Progress} */
const UNSENT = Object.freeze({ sending: false, refusal: null, done: 0 });

/**
 * The requests that are about what was picked with them: one hold of an item, one run of it, one
 * request to a machine, the item it is taken out of, one thing it waits for, one link, one pull request,
 * one comment or a reaction to it, one label, one file, whom a message goes to, which run is told something or
 * what is kept of it, or what a new item is started from.
 * @type {ReadonlySet<Ask>}
 */
const OF_PICK = new Set(/** @type {const} */ ([
  'new', 'lift', 'stop', 'resume', 'bring-in-base', 'publish', 'retarget', 'go-on-from', 'withdraw', 'apart', 'wait-no-more', 'unlink', 'drop-pr', 'write', 'edit-note', 'delete-note', 'react',
  'label', 'make-label', 'remove-file', 'tell', 'untell', 'remark', 'ask-review', 'go-back', 'name-run', 'name-session', 'note-run',
]));

/**
 * The requests that are refused because the words they are about, of a description, of a comment or to a
 * run, are others by now, or gone: what the window shows is read again then.
 * @type {ReadonlySet<Ask>}
 */
const OF_WORDS = new Set(/** @type {const} */ (['edit', 'edit-note', 'delete-note', 'react', 'tell', 'untell', 'remark', 'ask-review', 'go-back']));

/**
 * The request a form is about. Each hold of an item is lifted by a request of its own, and so are its
 * runs stopped; of any other an item has one at a time, whatever was picked with it.
 * @param {Ask} ask
 * @param {number | null} id the item it is about; none for a new one
 * @param {string} [pick] what was picked with it
 */
const keyOf = (ask, id, pick = '') => `${ask} ${id ?? ''} ${OF_PICK.has(ask) ? pick : ''}`;

/**
 * The form of a request.
 * @param {Ask} ask
 * @param {number | null} id
 * @param {string} [pick]
 * @returns {import('./kanban-uploads.js').OfForm}
 */
const formOf = (ask, id, pick = '') => ({ ask, item: id, pick, key: keyOf(ask, id, pick) });

/** @param {SendingDeps} deps */
export function createSending({ deliver, readBack, namesNow, files, newKey, storage, say, redraw, onSignedOut }) {
  const drafts = createDrafts({ storage });
  /** @type {Map<string, Progress>} */
  const requests = new Map();

  /** @param {string} key */
  const progressOf = (key) => requests.get(key) ?? UNSENT;

  /** @param {string} key @param {Partial<Progress>} change */
  const go = (key, change) => {
    requests.set(key, { ...progressOf(key), ...change });
    redraw();
  };

  /** Reads again what may show a request, beside what is said of it: that does not wait. @param {Ask} ask */
  const readBeside = (ask) => {
    readBack(ask).catch((error) => console.error('yw: the board could not be read again', error));
  };

  /** How many files are chosen in a form now. @param {import('./kanban-uploads.js').OfForm} form */
  const chosenIn = (form) => files.ofForm(form, false).choice.files.length;

  /**
   * A change as it goes to the server: what makes something new, under the key of its sending.
   * @param {import('./kanban-uploads.js').OfForm} form
   * @param {import('./kanban-requests.js').Change} asked
   * @param {boolean} whole whether what was typed makes all of it
   * @returns {import('./kanban-gateway.js').Change}
   */
  const underKey = (form, { makes, ...change }, whole) => {
    if (makes === undefined) {
      return change;
    }
    const told = JSON.stringify(change);
    const last = drafts.making(form);
    const key = last?.told === told ? last.key : newKey();
    drafts.going(form, { told, key, whole });
    return { ...change, body: { ...change.body, key } };
  };

  /**
   * Refuses a request. The items to answer about and the files go with the text they are about, so
   * none is kept when it was forgotten meanwhile.
   * @param {import('./kanban-uploads.js').OfForm} form
   * @param {End} end
   * @param {Refusal} refusal
   * @returns {Sent}
   */
  const refuse = (form, end, refusal) => {
    const kept = drafts.entries(form).length > 0;
    if (!kept) {
      files.forget(form);
    }
    go(form.key, { sending: false, refusal: kept ? refusal : { ...refusal, similar: [] } });
    return { kind: 'refused', end, ...refusal };
  };

  return {
    /** @param {Ask} ask @param {number | null} id @param {string} [pick] */
    progress: (ask, id, pick) => progressOf(keyOf(ask, id, pick)),

    /**
     * The files chosen in a form.
     * @param {Ask} ask
     * @param {number | null} id
     * @param {string} [pick]
     * @param {number} [beside] how many files the form has that were not chosen in it
     * @returns {import('./kanban-uploads.js').Attaching}
     */
    attaching(ask, id, pick, beside) {
      const form = formOf(ask, id, pick);
      const chosen = files.ofForm(form, progressOf(form.key).sending, beside);
      /**
       * Does it, and notes how many files are chosen then.
       * @template {readonly unknown[]} A
       * @template R
       * @param {(...given: A) => R} act
       */
      const noted = (act) => (/** @type {A} */ ...given) => {
        const answer = act(...given);
        drafts.withFiles(form, chosenIn(form));
        return answer;
      };
      return { ...chosen, add: noted(chosen.add), paste: noted(chosen.paste), take: noted(chosen.take) };
    },

    /**
     * What was typed into a form and is not made yet.
     * @param {Ask} ask
     * @param {number | null} id
     * @param {string} [pick]
     * @returns {Entries}
     */
    draft: (ask, id, pick) => drafts.entries(formOf(ask, id, pick)),

    /**
     * What was picked with each form of a request about an item that words are left in.
     * @param {Ask} ask
     * @param {number} id
     * @returns {readonly string[]}
     */
    unmade(ask, id) {
      const start = `${ask} ${id} `;
      return drafts.named(ask, start).map((key) => key.slice(start.length));
    },

    /**
     * What to say of what was left in a form; `''` when that is nothing.
     * @param {Ask} ask
     * @param {number | null} id
     * @param {string} [pick]
     * @param {boolean} [goesOn] whether the person typed since they opened it
     */
    left(ask, id, pick, goesOn = false) {
      const form = formOf(ask, id, pick);
      return leftText(ask, {
        hasWords: drafts.hasWords(form),
        sent: drafts.making(form),
        changed: drafts.isChanged(form),
        goesOn,
        filesGone: drafts.filesGone(form),
      });
    },

    /**
     * How many files were chosen in a form on an earlier page, which does not keep them, and in whose place
     * none was chosen since.
     * @param {Ask} ask
     * @param {number | null} id
     * @param {string} [pick]
     */
    filesGone: (ask, id, pick) => drafts.filesGone(formOf(ask, id, pick)),

    /**
     * Keeps what is typed into a form until it is made.
     * @param {Ask} ask
     * @param {number | null} id
     * @param {Entries} entries
     * @param {string} [pick]
     */
    keep(ask, id, entries, pick) {
      drafts.keep(formOf(ask, id, pick), entries);
    },

    /**
     * Forgets what was typed into a form, and what was refused of it. The files of one on its way go
     * where it goes.
     * @param {Ask} ask
     * @param {number | null} id
     * @param {string} [pick]
     */
    forget(ask, id, pick) {
      const form = formOf(ask, id, pick);
      drafts.forget(form);
      if (!progressOf(form.key).sending) {
        files.forget(form);
      }
      requests.set(form.key, { ...progressOf(form.key), refusal: null });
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
      const form = formOf(ask, subject?.id ?? null, pick);
      const { key } = form;
      const about = subject ?? { id: 0, label: '' };
      if (changeOf(ask, about, filled, similar) === null) {
        return refuse(form, 'unsent', { why: UNCHANGED, similar });
      }
      const nameOf = namesNow();
      go(key, { sending: true });
      try {
        const ready = await files.ready(form);
        const change = 'why' in ready ? null : changeOf(ask, about, alsoFilledWith(filled, ready.entries), similar);
        if (change === null) {
          return refuse(form, 'unsent', { why: 'why' in ready ? ready.why : UNCHANGED, similar });
        }
        const answer = await deliver(underKey(form, change, 'entries' in ready && ready.entries.length === 0));
        if (answer.kind === 'signed-out' || answer.kind === 'refused') {
          drafts.refused(form);
        }
        if (answer.kind === 'signed-out') {
          onSignedOut();
          return refuse(form, 'unsent', { why: SESSION_ENDED, similar });
        }
        if (answer.kind === 'refused') {
          if (OF_WORDS.has(ask)) {
            readBeside(ask);
          }
          const lacking = files.gone(form, goneIn(answer));
          return refuse(form, isUnheard(answer) ? 'unsent' : 'refused', {
            why: lacking.length === 0 ? refusalText(answer) : lackingText(lacking.length),
            similar: askedAbout(similar, similarIn(answer.details)),
            ...(lacking.length === 0 ? {} : { lacking }),
            ...(typeof answer.details.field === 'string' ? { field: answer.details.field } : {}),
          });
        }
        if (answer.kind === 'unknown') {
          readBeside(ask);
          return refuse(form, 'lost', { why: unansweredText(ask), similar });
        }
        const { body } = answer;
        drafts.made(form);
        const words = `${saidOf(ask, about, body, filled, nameOf)}${files.made(form, () => createdItem(body))}`;
        if (words !== '') {
          say(words);
        }
        await readBack(ask);
        drafts.forget(form);
        go(key, { sending: false, refusal: null, done: progressOf(key).done + 1 });
        return { kind: 'done', body: answer.body };
      } catch (error) {
        refuse(form, 'lost', { why: BROKEN, similar });
        throw error;
      }
    },
  };
}
