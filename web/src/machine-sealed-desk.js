// @ts-check
/**
 * Where a person reads and changes what a machine shows to whoever has the code of its terminal, so the
 * person types that first. The code goes to nobody: everything asked of the machine is sealed with it. Once
 * it opened something it is kept while the page is; one that opened nothing goes with the form.
 */

import { NO_CODE } from './machine-codes.js';
import { formDesk } from './machine-form-desk.js';
import { askSealed } from './machine-sealed.js';

/**
 * Why there is nothing to show, whatever was asked for: the browser seals nothing on this page; the person
 * typed no code yet; or the machine opened nothing, or was understood in no way.
 * @typedef {'insecure' | 'no_code' | import('./machine-sealed.js').Unread['why']} Locked
 */

/** Runs that are in the way of a change, each with why. @typedef {{ is: 'runs_at_work', runs: readonly { run: string, why: string }[] }} RunsInTheWay */

/**
 * What a kind of sealed form knows of itself; what it does with a machine that tells nothing sure is the
 * same for all of them.
 * @template {{ digest: string, made: readonly string[] }} S
 * @template T
 * @template {string} C
 * @template {{ is: string }} R
 * @template {{ is: string }} U
 * @typedef {Omit<import('./machine-form-desk.js').FormRules<S, T, C, R, U>, 'misfit' | 'givesUp' | 'isUnsettled' | 'endsTyped'>} SealedRules
 */

/** What is the same for every sealed form. */
const ALIKE = Object.freeze({
  misfit: () => null,
  givesUp: (/** @type {string} */ key) => ({ gives_up: key }),
  // The first two come without a seal: whoever has the token of the member can write them, or a listener that
  // was started again since the change was made.
  isUnsettled: (/** @type {string} */ why) => why === 'not_opened' || why === 'commands' || why === 'unread',
  // What the person agreed to was the change as it stood then.
  endsTyped: (/** @type {{ is: string }} */ { is }) => is === 'runs_at_work',
});

/**
 * What a page gives every sealed form.
 * @template H
 * @typedef {object} SealedDeskDeps
 * @property {import('./kanban-gateway.js').KanbanGateway['send']} send
 * @property {import('./kanban-gateway.js').KanbanGateway['sealed']} sealed
 * @property {ReturnType<typeof import('./machine-seal.js').sealing> | null} sealing `null` where the browser seals nothing
 * @property {import('./machine-codes.js').MachineCodes} codes
 * @property {import('./coalesce.js').Timer<H>} timer
 * @property {() => string} newKey a name nobody else gives to a change
 * @property {() => void} onChange
 * @property {() => void} onSaved
 * @property {() => void} onSignedOut
 */

/**
 * What the elements of a sealed form ask of its desk.
 * @typedef {object} SealedActs
 * @property {(listener: string) => Pick<import('./machine-codes.js').Code, 'typed' | 'refused'>} code
 * @property {(listener: string, typed: string) => void} typeCode
 * @property {(listener: string) => Promise<void>} again
 * @property {(listener: string) => Promise<void>} save
 * @property {(listener: string) => Promise<void>} saveAnyway
 * @property {(listener: string) => void} close
 */

/**
 * @template H
 * @template {{ digest: string, made: readonly string[] }} S
 * @template T
 * @template {string} C
 * @template {{ is: string }} R
 * @template {{ is: string }} U
 * @param {SealedDeskDeps<H> & {
 *   about: string,
 *   parse: (opened: unknown) => import('./machine-form-desk.js').Answer<S, C, R>,
 *   rules: SealedRules<S, T, C | Locked, R, U>,
 *   onStanding?: (listener: string, standing: S) => void,
 * }} deps `about` is what the machine is asked about, and `onStanding` hears how that stands whenever the
 *   form does
 */
export function sealedDesk({ about, parse, rules, onStanding = () => {}, send, sealed, sealing, codes, timer, onChange, ...kept }) {
  /** Takes what the person typed for a code; whether it is one. @param {string} listener */
  const enter = (listener) => {
    const signs = sealing?.codeOf(codes.of(listener).typed.trim()) ?? null;
    codes.set(listener, { signs, refused: signs === null ? { why: 'no_code' } : null });
    if (signs === null) {
      onChange();
    }
    return signs !== null;
  };

  /** Keeps what an answer tells of the code it was asked with. @param {string} listener @param {C | Locked | null} why why the machine showed nothing */
  const learn = (listener, why) => {
    if (why === 'not_opened') {
      codes.set(listener, codes.of(listener).opens ? { ...NO_CODE, refused: { why: 'restarted' } } : { refused: { why: 'not_opened' } });
    } else if (why !== 'commands' && why !== 'no_code') {
      codes.set(listener, { opens: true });
    }
  };

  /**
   * Asks a machine with its code, and judges that code by nothing.
   * @param {string} listener
   * @param {Readonly<Record<string, unknown>>} wants
   * @param {AbortSignal} signal
   * @returns {Promise<import('./machine-ask.js').Heard<import('./machine-form-desk.js').Answer<S, C | Locked, R>>>}
   */
  const ask = async (listener, wants, signal) => {
    const { signs } = codes.of(listener);
    return sealing === null || signs === null
      ? { kind: 'answered', answer: { kind: 'closed', why: 'no_code' } }
      : askSealed({ send, sealed, timer, open: () => sealing.open(signs, listener), parse }, listener, { about, ...wants }, signal);
  };

  /** @param {{ is: 'changed', standing: S } | R} refusal @returns {refusal is { is: 'changed', standing: S }} */
  const isMoved = (refusal) => refusal.is === 'changed';

  /** Asks for whoever waits at the form. @type {typeof ask} */
  const askForForm = async (listener, wants, signal) => {
    const heard = await ask(listener, wants, signal);
    if (heard.kind === 'answered') {
      const { answer } = heard;
      learn(listener, answer.kind === 'closed' ? answer.why : null);
      if (answer.kind === 'stands') {
        onStanding(listener, answer.standing);
      } else if (answer.kind === 'refused' && isMoved(answer.refusal)) {
        onStanding(listener, answer.refusal.standing);
      }
    }
    return heard;
  };

  const desk = formDesk({ ...kept, onChange, rules: { ...rules, ...ALIKE }, ask: askForForm });

  /** What is open for a machine. @param {string} listener */
  const cardOf = (listener) => desk.opened().find(({ machine }) => machine.listener === listener)?.card ?? null;

  /** @param {{ is: string } | null} unsaved @returns {unsaved is RunsInTheWay} */
  const isInTheWay = (unsaved) => unsaved?.is === 'runs_at_work';

  return {
    ...desk,

    cardOf,

    /** How what a machine shows stands, for whoever does not wait at its form. @param {string} listener @param {AbortSignal} signal */
    look: (listener, signal) => ask(listener, { want: 'read' }, signal),

    /** The code of a machine as it is typed, and why it opened nothing. @type {SealedActs['code']} */
    code: (listener) => {
      const { typed, refused } = codes.of(listener);
      return { typed, refused };
    },

    /** @type {SealedActs['typeCode']} */
    typeCode(listener, typed) {
      codes.set(listener, { typed });
      onChange();
    },

    /** Opens the form of a machine, or what the person has to do first. @param {import('./kanban-control.js').Machine} machine */
    open: (machine) => desk.open(machine, sealing === null ? 'insecure' : codes.of(machine.listener).opens ? null : 'no_code'),

    /** Asks a machine with the code that is typed. @type {SealedActs['again']} */
    async again(listener) {
      const kind = cardOf(listener)?.kind;
      if ((kind === 'closed' || kind === 'unheard') && enter(listener)) {
        await desk.again(listener);
      }
    },

    /** @type {SealedActs['close']} */
    close(listener) {
      if (!codes.of(listener).opens) {
        codes.forget(listener);
      }
      desk.close(listener);
    },

    /** Saves what was typed. Whether an earlier change was made the machine is asked with the code that is typed now. @type {SealedActs['save']} */
    async save(listener) {
      const card = cardOf(listener);
      if (card?.kind === 'form' && card.unsaved?.is === 'unknown' && card.busy === null && !enter(listener)) {
        return;
      }
      await desk.save(listener);
    },

    /** Saves what was typed despite the runs that the person was shown. @type {SealedActs['saveAnyway']} */
    async saveAnyway(listener) {
      const card = cardOf(listener);
      const unsaved = card?.kind === 'form' ? card.unsaved : null;
      if (isInTheWay(unsaved)) {
        await desk.save(listener, { despite: unsaved.runs.map(({ run }) => run) });
      }
    },
  };
}
