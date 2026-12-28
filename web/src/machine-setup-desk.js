// @ts-check
/**
 * Where a person reads and changes how the runs of their machines work. What stands in a card is kept
 * here, not in the page's elements: a machine can stop listening while its form is open, and what was
 * typed stays all the same.
 *
 * A change that got no answer may have been made. The page gives each a key, and the machine tells which
 * it made, so the page asks it then how its file stands. A change is asked for once more only by the
 * person.
 */

import { SESSION_ENDED } from './kanban-outcomes.js';
import { askMachine } from './machine-ask.js';
import { asksNothing, formOf, placeOf, stopOf, wantedOf } from './machine-setup-form.js';
import { movedTo } from './machine-setup-moved.js';
import { fileSays } from './machine-setup-words.js';

/** @typedef {import('./kanban-control.js').Machine} Machine */
/** @typedef {import('./machine-setup.js').SetupAnswer} SetupAnswer */
/** @typedef {import('./machine-setup-form.js').SetupForm} SetupForm */
/** @typedef {import('./machine-setup-form.js').Typed} Typed */

/**
 * Why a machine tells nothing: nobody listens there; the yw there is too old to be asked this; it did
 * not answer in time; or the server could not be reached.
 * @typedef {'nobody' | 'old' | 'silent' | 'failed'} Unheard
 */

/**
 * Why a form was not saved: the field at a place cannot be so; the file changed meanwhile; it changed, and
 * what it does not say of the form can be changed only there; runs would not go on; a file is a link or
 * could not be written; the file is as it was, although it was sent;
 * whether the change with a key was made is not known, and why; the machine was not reached; the file is
 * of no use by now; or in the server's own words.
 * @typedef {{ is: 'field', place: string, why: string }
 *   | Extract<import('./machine-setup.js').Refusal, { is: 'runs_at_work' | 'linked' | 'not_written' }>
 *   | { is: 'moved' | 'rest_in_file' | 'lost' }
 *   | { is: 'unknown', key: string, why: Unheard | import('./machine-setup.js').Closed }
 *   | { is: 'unheard', why: Unheard }
 *   | { is: 'closed', why: import('./machine-setup.js').Closed }
 *   | { is: 'said', why: string }} Unsaved
 */

/**
 * What a card is at: its setup is read; it could not be, or there is none; or its form is open, which
 * is being saved, or looked after once no answer came, or waits for the person.
 * @typedef {{ kind: 'reading' }
 *   | { kind: 'unheard', why: Unheard }
 *   | { kind: 'closed', why: import('./machine-setup.js').Closed }
 *   | { kind: 'form', form: SetupForm, busy: 'saving' | 'looking' | null, unsaved: Unsaved | null }} Card
 */

/** What is open for a machine, named as it was when it was opened. @typedef {{ machine: Machine, card: Card }} Opened */

/** What the server refuses an ask with. @type {Readonly<Record<string, Unheard>>} */
const UNHEARD = Object.freeze({ nobody_listens: 'nobody', run_setup_unsupported: 'old' });

/** What a field of the request begins with, in a refusal of the server. */
const WANTED = 'wanted.';

/** A form as it was sent, and the key of the change it asked for. @typedef {{ form: SetupForm, key: string }} Sent */

/** What a change came to: it is saved, or the form as it goes on and why it is not. @typedef {'saved' | { form: SetupForm, unsaved: Unsaved }} Came */

/**
 * Why the server passed a change on to no machine.
 * @param {SetupForm} form
 * @param {{ code: string, message: string, details: Readonly<Record<string, unknown>> }} refusal
 * @returns {Unsaved}
 */
function unasked({ typed }, { code, message, details: { field, why } }) {
  if (typeof field === 'string' && field.startsWith(WANTED) && typeof why === 'string') {
    return { is: 'field', place: placeOf(typed, field.slice(WANTED.length)), why };
  }
  const unheard = UNHEARD[code];
  return unheard === undefined ? { is: 'said', why: message } : { is: 'unheard', why: unheard };
}

/**
 * What a change came to by the file that is another since: it was made, whatever the file says by now, or
 * somebody else changed the file before, and can have written the same.
 * @param {Sent} sent
 * @param {import('./machine-setup.js').Standing} standing
 * @returns {Came}
 */
function cameTo({ form, key }, standing) {
  if (standing.made.includes(key)) {
    return 'saved';
  }
  const moved = movedTo(form, standing);
  if (!asksNothing(moved)) {
    return { form: moved, unsaved: { is: 'moved' } };
  }
  return fileSays(moved).size === 0 ? 'saved' : { form: moved, unsaved: { is: 'rest_in_file' } };
}

/** @param {Sent} sent @param {SetupAnswer} answer @returns {Came} */
function cameOf(sent, answer) {
  const { form } = sent;
  if (answer.kind === 'stands') {
    return 'saved';
  }
  if (answer.kind === 'closed') {
    return { form, unsaved: { is: 'closed', why: answer.why } };
  }
  const { refusal } = answer;
  switch (refusal.is) {
    case 'changed':
      return cameTo(sent, refusal.standing);
    case 'field':
      return { form, unsaved: { is: 'field', place: placeOf(form.typed, refusal.field), why: refusal.why } };
    default:
      return { form, unsaved: refusal };
  }
}

/**
 * Whether nothing can be typed into a form: it is on its way, or nobody knows yet whether what it says was
 * saved. Something else typed meanwhile would be asked of a file that nobody saw.
 * @param {Extract<Card, { kind: 'form' }>} card
 */
export const isLocked = ({ busy, unsaved }) => busy !== null || unsaved?.is === 'unknown';

/**
 * @template H
 * @typedef {object} SetupDeskDeps
 * @property {import('./kanban-gateway.js').KanbanGateway['send']} send
 * @property {import('./kanban-gateway.js').KanbanGateway['setup']} setup
 * @property {import('./coalesce.js').Timer<H>} timer
 * @property {() => string} newKey a name nobody else gives to a change
 * @property {() => void} onChange
 * @property {() => void} onSaved
 * @property {() => void} onSignedOut
 */

/** @typedef {ReturnType<typeof setupDesk>} SetupDesk */

/**
 * @template H
 * @param {SetupDeskDeps<H>} deps
 */
export function setupDesk({ send, setup, timer, newKey, onChange, onSaved, onSignedOut }) {
  /** What is open, by the checkout. @type {Map<string, Opened & { asking: AbortController }>} */
  const opened = new Map();
  /** The machines whose form was saved last, until it is opened again. @type {Set<string>} */
  const saved = new Set();

  /** @param {string} listener @param {Card} card */
  const set = (listener, card) => {
    const open = opened.get(listener);
    if (open !== undefined) {
      opened.set(listener, { ...open, card });
      onChange();
    }
  };

  /**
   * @param {string} listener
   * @param {Readonly<Record<string, unknown>>} body
   * @param {AbortSignal} signal
   */
  const ask = (listener, body, signal) => {
    const path = `/run-listeners/${listener}/asks`;
    return askMachine({
      make: () => send({ method: 'POST', path, body }),
      read: (number) => setup(listener, number, signal),
      timer,
      // The machine may be at the change by now, whoever sees the page.
      leaves: () => false,
    }, signal);
  };

  /**
   * What a machine says of how its runs work; `null` when nobody waits for it any more.
   * @param {string} listener
   * @param {AbortSignal} signal
   * @returns {Promise<Extract<SetupAnswer, { kind: 'stands' | 'closed' }> | { kind: 'unheard', why: Unheard } | null>}
   */
  const look = async (listener, signal) => {
    const heard = await ask(listener, { want: 'read' }, signal);
    switch (heard.kind) {
      case 'given-up':
        return null;
      case 'answered':
        return heard.answer.kind === 'refused' ? { kind: 'unheard', why: 'failed' } : heard.answer;
      case 'refused':
        return { kind: 'unheard', why: UNHEARD[heard.code] ?? 'failed' };
      case 'silent':
        return { kind: 'unheard', why: 'silent' };
      case 'signed-out':
        onSignedOut();
        return { kind: 'unheard', why: 'failed' };
      default:
        return { kind: 'unheard', why: 'failed' };
    }
  };

  /** @param {string} listener @param {AbortSignal} signal */
  const read = async (listener, signal) => {
    set(listener, { kind: 'reading' });
    const now = await look(listener, signal);
    if (now !== null && !signal.aborted) {
      set(listener, now.kind === 'stands' ? { kind: 'form', form: formOf(now.standing), busy: null, unsaved: null } : now);
    }
  };

  /** @param {string} listener */
  const close = (listener) => {
    opened.get(listener)?.asking.abort();
    opened.delete(listener);
    onChange();
  };

  /**
   * What the file came to after a change of which nothing was heard; `null` when nobody waits for it any
   * more.
   * @param {string} listener
   * @param {Sent} sent
   * @param {AbortSignal} signal
   * @returns {Promise<Came | null>}
   */
  const lookAfter = async (listener, sent, signal) => {
    const { form, key } = sent;
    set(listener, { kind: 'form', form, busy: 'looking', unsaved: null });
    const now = await look(listener, signal);
    if (now === null) {
      return null;
    }
    if (now.kind !== 'stands') {
      return { form, unsaved: { is: 'unknown', key, why: now.why } };
    }
    const { digest, made } = now.standing;
    return digest === form.standing.digest && !made.includes(key) ? { form, unsaved: { is: 'lost' } } : cameTo(sent, now.standing);
  };

  /**
   * Has the machine change its file; `null` when nobody waits for what comes of it any more.
   * @param {string} listener
   * @param {Sent} sent
   * @param {AbortSignal} signal
   * @returns {Promise<Came | null>}
   */
  const change = async (listener, sent, signal) => {
    const { form, key } = sent;
    const heard = await ask(listener, { want: 'change', key, seen: form.standing.digest, wanted: wantedOf(form) }, signal);
    switch (heard.kind) {
      case 'given-up':
        return null;
      case 'answered':
        return cameOf(sent, heard.answer);
      case 'refused':
        return { form, unsaved: unasked(form, heard) };
      case 'signed-out':
        onSignedOut();
        return { form, unsaved: { is: 'said', why: SESSION_ENDED } };
      default:
        return lookAfter(listener, sent, signal);
    }
  };

  /** Shows what a change came to. @param {string} listener @param {Came | null} came @param {AbortSignal} signal */
  const settle = (listener, came, signal) => {
    if (came === null || signal.aborted) {
      return;
    }
    if (came === 'saved') {
      saved.add(listener);
      close(listener);
      onSaved();
      return;
    }
    set(listener, { kind: 'form', busy: null, ...came });
  };

  return {
    /** What is open, in the order it was opened. @returns {readonly Opened[]} */
    opened: () => [...opened.values()],

    /** Whether what was typed for a machine was saved, and nothing is open for it since. @param {string} listener */
    isSaved: (listener) => saved.has(listener),

    /** Opens the form of a machine once the machine told how its runs work. @param {Machine} machine */
    async open(machine) {
      const { listener } = machine;
      if (!opened.has(listener)) {
        const asking = new AbortController();
        saved.delete(listener);
        opened.set(listener, { machine, card: { kind: 'reading' }, asking });
        await read(listener, asking.signal);
      }
    },

    /** Asks a machine once more that told nothing to change. @param {string} listener */
    async again(listener) {
      const open = opened.get(listener);
      if (open?.card.kind === 'unheard' || open?.card.kind === 'closed') {
        await read(listener, open.asking.signal);
      }
    },

    close,

    /**
     * Takes what the person typed; why the form was not saved stays until it is sent again.
     * @param {string} listener
     * @param {(typed: Typed) => Typed} change
     */
    type(listener, change) {
      const card = opened.get(listener)?.card;
      if (card?.kind === 'form' && !isLocked(card)) {
        set(listener, { ...card, form: { ...card.form, typed: change(card.form.typed) } });
      }
    },

    /**
     * Saves what was typed. A form that asks for nothing is closed, and one of which nobody knows whether
     * it was saved is looked after once more.
     * @param {string} listener
     */
    async save(listener) {
      const open = opened.get(listener);
      if (open?.card.kind !== 'form' || open.card.busy !== null) {
        return;
      }
      const { form, unsaved } = open.card;
      const { signal } = open.asking;
      if (unsaved?.is === 'unknown') {
        settle(listener, await lookAfter(listener, { form, key: unsaved.key }, signal), signal);
        return;
      }
      if (asksNothing(form)) {
        close(listener);
        return;
      }
      const stop = stopOf(form);
      if (stop !== null) {
        set(listener, { kind: 'form', form, busy: null, unsaved: { is: 'field', ...stop } });
        return;
      }
      set(listener, { kind: 'form', form, busy: 'saving', unsaved: null });
      settle(listener, await change(listener, { form, key: newKey() }, signal), signal);
    },

    /** Asks nothing more. */
    stop() {
      for (const { asking } of opened.values()) {
        asking.abort();
      }
      opened.clear();
    },
  };
}
