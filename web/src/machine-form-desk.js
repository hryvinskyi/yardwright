// @ts-check
/**
 * What is open for the person's machines while they change what a file there says, whichever form it is.
 * What stands in a card is kept here, not in the page's elements: a machine can stop listening while its
 * form is open, and what was typed stays all the same.
 *
 * A change that got no answer may have been made. The page gives each a key, and the machine tells which
 * it made, so the page asks it then how its file stands. That look names the change where the machine can
 * be told not to make it any more. A change is asked for once more only by the person.
 */

import { SESSION_ENDED } from './kanban-outcomes.js';

/** @typedef {import('./kanban-control.js').Machine} Machine */

/**
 * Why a machine tells nothing: nobody listens there; the yw there is too old to be asked this; it did
 * not answer in time; or the server could not be reached.
 * @typedef {'nobody' | 'old' | 'silent' | 'failed'} Unheard
 */

/**
 * A form: how the file stood when it was last read, and what is typed. `hasMoved`: the file changed after
 * the person began.
 * @template S
 * @template T
 * @typedef {{ standing: S, typed: T, hasMoved: boolean }} Form
 */

/**
 * What a machine answers: how the file stands, why there is nothing to show, or why nothing was changed.
 * `C` is why it is closed and `R` why it refuses, besides that the file is another by now.
 * @template S
 * @template C
 * @template R
 * @typedef {{ kind: 'stands', standing: S } | { kind: 'closed', why: C } | { kind: 'refused', refusal: { is: 'changed', standing: S } | R }} Answer
 */

/**
 * Why a form was not saved: the field at a place cannot be so; the file changed meanwhile; it changed, and
 * what it does not say of the form can be changed only there; the file is as it was, although it was sent;
 * whether the change with a key was made is not known, and why; the machine was not reached; there is
 * nothing to change by now; in the server's own words; or what this form is refused for besides, `U`.
 * @template C
 * @template U
 * @typedef {{ is: 'field', place: string, why: string }
 *   | { is: 'moved' | 'rest_in_file' | 'lost' }
 *   | { is: 'unknown', key: string, why: Unheard | C }
 *   | { is: 'unheard', why: Unheard }
 *   | { is: 'closed', why: C }
 *   | { is: 'said', why: string }
 *   | U} Unsaved
 */

/**
 * What a card is at: its machine is asked; it told nothing, or there is nothing to show; or its form is
 * open, which is being saved, or looked after once no answer came, or waits for the person.
 * @template F
 * @template C
 * @template U
 * @typedef {{ kind: 'reading' }
 *   | { kind: 'unheard', why: Unheard }
 *   | { kind: 'closed', why: C }
 *   | { kind: 'form', form: F, busy: 'saving' | 'looking' | null, unsaved: Unsaved<C, U> | null }} Card
 */

/** What the server refuses an ask with. @type {Readonly<Record<string, Unheard>>} */
const UNHEARD = Object.freeze({ nobody_listens: 'nobody', run_setup_unsupported: 'old', end_unsupported: 'old' });

/**
 * Why a machine told nothing, by what came of an ask that it did not answer.
 * @param {Exclude<import('./machine-ask.js').Heard<never>, { kind: 'answered' | 'given-up' }>} heard
 * @returns {Unheard}
 */
export const unheardOf = (heard) => {
  switch (heard.kind) {
    case 'refused':
      return UNHEARD[heard.code] ?? 'failed';
    case 'silent':
      return 'silent';
    default:
      return 'failed';
  }
};

/**
 * Whether nothing can be typed into a form: it is on its way, or nobody knows yet whether what it says was
 * saved. Something else typed meanwhile would be asked of a file that nobody saw.
 * @param {{ busy: 'saving' | 'looking' | null, unsaved: { is: string } | null }} card
 */
export const isLocked = ({ busy, unsaved }) => busy !== null || unsaved?.is === 'unknown';

/** @typedef {Extract<import('./kanban-gateway.js').ChangeOutcome, { kind: 'refused' }>} ServerRefusal */

/**
 * What one kind of form knows of itself.
 * @template {{ digest: string | null, made: readonly string[] }} S
 * @template T
 * @template C
 * @template {{ is: string }} R
 * @template {{ is: string }} U
 * @typedef {object} FormRules
 * @property {(standing: S) => Form<S, T>} formOf
 * @property {(form: Form<S, T>) => Readonly<Record<string, unknown>>} wantedOf what it asks for
 * @property {(form: Form<S, T>) => boolean} asksNothing
 * @property {(form: Form<S, T>) => { place: string, why: string } | null} stopOf why it cannot be sent
 * @property {(form: Form<S, T>, standing: S) => Form<S, T>} movedTo the form once the file changed
 * @property {(form: Form<S, T>) => boolean} hasRest whether something else is typed that only the file changes
 * @property {(form: Form<S, T>, refusal: R) => Unsaved<C, U>} refused
 * @property {(form: Form<S, T>, refusal: ServerRefusal) => { place: string, why: string } | null} misfit the
 *   field that the server refused before it passed the change on
 * @property {(key: string) => Readonly<Record<string, unknown>>} givesUp what a look after the change with a
 *   key asks besides, so that the machine does not make that change once the page told what came of it
 * @property {(why: C) => boolean} isUnsettled whether a machine that is closed for that may have made the
 *   change all the same
 * @property {(unsaved: Unsaved<C, U>) => boolean} endsTyped whether what is said of a form holds no more once
 *   the person types on
 */

/**
 * @template {{ digest: string | null, made: readonly string[] }} S
 * @template T
 * @template C
 * @template {{ is: string }} R
 * @template {{ is: string }} U
 * @typedef {object} FormDeskDeps
 * @property {(listener: string, wants: Readonly<Record<string, unknown>>, signal: AbortSignal) => Promise<import('./machine-ask.js').Heard<Answer<S, C, R>>>} ask
 * @property {FormRules<S, T, C, R, U>} rules
 * @property {() => string} newKey a name nobody else gives to a change
 * @property {() => void} onChange
 * @property {() => void} onSaved
 * @property {() => void} onSignedOut
 */

/**
 * @template {{ digest: string | null, made: readonly string[] }} S
 * @template T
 * @template C
 * @template {{ is: string }} R
 * @template {{ is: string }} U
 * @param {FormDeskDeps<S, T, C, R, U>} deps
 */
export function formDesk({ ask, rules, newKey, onChange, onSaved, onSignedOut }) {
  /** @typedef {Form<S, T>} F */
  /** @typedef {Card<F, C, U>} OneCard */
  /** A form as it was sent, and the key of the change it asked for. @typedef {{ form: F, key: string }} Sent */
  /** What a change came to: the form that the file holds now, or the form as it goes on and why it is not saved. @typedef {{ saved: F } | { form: F, unsaved: Unsaved<C, U> }} Came */

  /** What is open, by the checkout; a machine is named as it was when it was opened. @type {Map<string, { machine: Machine, card: OneCard, asking: AbortController }>} */
  const opened = new Map();
  /** The form that was saved last for a machine, until something is opened for it again. @type {Map<string, F>} */
  const saved = new Map();

  /** @param {string} listener @param {OneCard} card */
  const set = (listener, card) => {
    const open = opened.get(listener);
    if (open !== undefined) {
      opened.set(listener, { ...open, card });
      onChange();
    }
  };

  /**
   * How the file of a machine stands; `null` when nobody waits for it any more.
   * @param {string} listener
   * @param {Readonly<Record<string, unknown>>} beside what is asked besides
   * @param {AbortSignal} signal
   * @returns {Promise<{ kind: 'stands', standing: S } | { kind: 'closed', why: C } | { kind: 'unheard', why: Unheard } | null>}
   */
  const look = async (listener, beside, signal) => {
    const heard = await ask(listener, { want: 'read', ...beside }, signal);
    switch (heard.kind) {
      case 'given-up':
        return null;
      case 'answered':
        return heard.answer.kind === 'refused' ? { kind: 'unheard', why: 'failed' } : heard.answer;
      case 'signed-out':
        onSignedOut();
        return { kind: 'unheard', why: unheardOf(heard) };
      default:
        return { kind: 'unheard', why: unheardOf(heard) };
    }
  };

  /** @param {string} listener @param {AbortSignal} signal */
  const read = async (listener, signal) => {
    set(listener, { kind: 'reading' });
    const now = await look(listener, {}, signal);
    if (now !== null && !signal.aborted) {
      set(listener, now.kind === 'stands' ? { kind: 'form', form: rules.formOf(now.standing), busy: null, unsaved: null } : now);
    }
  };

  /** @param {string} listener */
  const close = (listener) => {
    opened.get(listener)?.asking.abort();
    opened.delete(listener);
    onChange();
  };

  /**
   * What a change came to by the file that is another since: it was made, whatever the file says by now, or
   * somebody else changed the file before, and can have written the same.
   * @param {Sent} sent
   * @param {S} standing
   * @returns {Came}
   */
  const cameTo = ({ form, key }, standing) => {
    if (standing.made.includes(key)) {
      return { saved: form };
    }
    const moved = rules.movedTo(form, standing);
    if (!rules.asksNothing(moved)) {
      return { form: moved, unsaved: { is: 'moved' } };
    }
    return rules.hasRest(moved) ? { form: moved, unsaved: { is: 'rest_in_file' } } : { saved: moved };
  };

  /** @param {{ is: 'changed', standing: S } | R} refusal @returns {refusal is { is: 'changed', standing: S }} */
  const isMoved = (refusal) => refusal.is === 'changed';

  /** @param {Unsaved<C, U> | null} unsaved @returns {unsaved is { is: 'unknown', key: string, why: Unheard | C }} */
  const isUnknown = (unsaved) => unsaved?.is === 'unknown';

  /** @param {Sent} sent @param {Answer<S, C, R>} answer @returns {Came} */
  const cameOf = (sent, answer) => {
    const { form, key } = sent;
    if (answer.kind === 'stands') {
      return { saved: form };
    }
    if (answer.kind === 'closed') {
      const { why } = answer;
      return { form, unsaved: rules.isUnsettled(why) ? { is: 'unknown', key, why } : { is: 'closed', why } };
    }
    const { refusal } = answer;
    return isMoved(refusal) ? cameTo(sent, refusal.standing) : { form, unsaved: rules.refused(form, refusal) };
  };

  /** Why the server passed a change on to no machine. @param {F} form @param {ServerRefusal} refusal @returns {Unsaved<C, U>} */
  const unasked = (form, refusal) => {
    const field = rules.misfit(form, refusal);
    if (field !== null) {
      return { is: 'field', ...field };
    }
    const unheard = UNHEARD[refusal.code];
    return unheard === undefined ? { is: 'said', why: refusal.message } : { is: 'unheard', why: unheard };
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
    const now = await look(listener, rules.givesUp(key), signal);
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
   * @param {Readonly<Record<string, unknown>>} beside
   * @param {AbortSignal} signal
   * @returns {Promise<Came | null>}
   */
  const change = async (listener, sent, beside, signal) => {
    const { form, key } = sent;
    const heard = await ask(listener, { want: 'change', key, seen: form.standing.digest, wanted: rules.wantedOf(form), ...beside }, signal);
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

  /** Shows what the change of a form came to. @param {string} listener @param {Came | null} came @param {AbortSignal} signal */
  const settle = (listener, came, signal) => {
    if (came === null || signal.aborted) {
      return;
    }
    if ('saved' in came) {
      saved.set(listener, came.saved);
      close(listener);
      onSaved();
      return;
    }
    set(listener, { kind: 'form', busy: null, ...came });
  };

  return {
    /** What is open, in the order it was opened. @returns {readonly { machine: Machine, card: OneCard }[]} */
    opened: () => [...opened.values()],

    /** Whether what was typed for a machine was saved, and nothing was opened for it since. @param {string} listener */
    isSaved: (listener) => saved.has(listener),

    /** The form that was saved so. @param {string} listener */
    savedForm: (listener) => saved.get(listener) ?? null,

    /** Says no more that what was typed for a machine was saved. @param {string} listener */
    unsay: (listener) => {
      saved.delete(listener);
    },

    /**
     * Opens the form of a machine once the machine told how its file stands.
     * @param {Machine} machine
     * @param {C | null} [why] why the machine is not asked before the person does something about it
     */
    async open(machine, why = null) {
      const { listener } = machine;
      if (opened.has(listener)) {
        return;
      }
      const asking = new AbortController();
      saved.delete(listener);
      opened.set(listener, { machine, card: why === null ? { kind: 'reading' } : { kind: 'closed', why }, asking });
      if (why === null) {
        await read(listener, asking.signal);
      } else {
        onChange();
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
     * Takes what the person typed; why the form was not saved stays until it is sent again, where it still
     * holds.
     * @param {string} listener
     * @param {(typed: T) => T} change
     */
    type(listener, change) {
      const card = opened.get(listener)?.card;
      if (card?.kind === 'form' && !isLocked(card)) {
        const { form, unsaved } = card;
        set(listener, {
          ...card,
          form: { ...form, typed: change(form.typed) },
          unsaved: unsaved !== null && rules.endsTyped(unsaved) ? null : unsaved,
        });
      }
    },

    /**
     * Saves what was typed. A form that asks for nothing is closed, and one of which nobody knows whether
     * it was saved is looked after once more.
     * @param {string} listener
     * @param {Readonly<Record<string, unknown>>} [beside] what goes with the change
     */
    async save(listener, beside = {}) {
      const open = opened.get(listener);
      if (open?.card.kind !== 'form' || open.card.busy !== null) {
        return;
      }
      const { form, unsaved } = open.card;
      const { signal } = open.asking;
      if (isUnknown(unsaved)) {
        settle(listener, await lookAfter(listener, { form, key: unsaved.key }, signal), signal);
        return;
      }
      if (rules.asksNothing(form)) {
        close(listener);
        return;
      }
      const stop = rules.stopOf(form);
      if (stop !== null) {
        set(listener, { kind: 'form', form, busy: null, unsaved: { is: 'field', ...stop } });
        return;
      }
      set(listener, { kind: 'form', form, busy: 'saving', unsaved: null });
      settle(listener, await change(listener, { form, key: newKey() }, beside, signal), signal);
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
