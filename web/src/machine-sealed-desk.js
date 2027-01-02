// @ts-check
/** Where a person reads and changes what a machine shows to whoever has the code of its terminal. */

import { formDesk } from './machine-form-desk.js';
import { askingWithCode } from './machine-with-code.js';

/** @typedef {import('./machine-with-code.js').Locked} Locked */

/** Runs that are in the way of a change, each with why. @typedef {{ is: 'runs_at_work', runs: readonly { run: string, why: string }[] }} RunsInTheWay */

/**
 * What a kind of sealed form knows of itself; what it does with a machine that tells nothing sure is the
 * same for all of them.
 * @template {{ digest: string | null, made: readonly string[] }} S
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
 * @typedef {import('./machine-with-code.js').CodeDeps<H> & {
 *   newKey: () => string,
 *   onSaved: () => void,
 *   onSignedOut: () => void,
 * }} SealedDeskDeps `newKey` makes a name nobody else gives to a change
 */

/**
 * What the elements of a sealed form ask of its desk.
 * @typedef {import('./machine-with-code.js').CodeActs & {
 *   save: (listener: string) => Promise<void>,
 *   saveAnyway: (listener: string) => Promise<void>,
 * }} SealedActs
 */

/**
 * @template H
 * @template {{ digest: string | null, made: readonly string[] }} S
 * @template T
 * @template {string} C
 * @template {{ is: string }} R
 * @template {{ is: string }} U
 * @param {SealedDeskDeps<H> & {
 *   about: string,
 *   parse: (opened: unknown) => import('./machine-form-desk.js').Answer<S, C, R>,
 *   rules: SealedRules<S, T, C | Locked, R, U>,
 *   beside?: (listener: string) => Readonly<Record<string, unknown>>,
 *   onStanding?: (listener: string, standing: S) => void,
 * }} deps `about` is what the machine is asked about, `beside` what every ask says besides, and `onStanding`
 *   hears how that stands whenever the form does
 */
export function sealedDesk({ about, parse, rules, beside = () => ({}), onStanding = () => {}, send, sealed, sealing, codes, timer, onChange, ...kept }) {
  const { stopOf, enter, learn, leave, ask, code, typeCode } = askingWithCode({ about, parse, send, sealed, sealing, codes, timer, onChange });

  /** @param {{ is: 'changed', standing: S } | R} refusal @returns {refusal is { is: 'changed', standing: S }} */
  const isMoved = (refusal) => refusal.is === 'changed';

  /** Asks for whoever waits at the form. @type {typeof ask} */
  const askForForm = async (listener, wants, signal) => {
    const heard = await ask(listener, { ...wants, ...beside(listener) }, signal);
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
    look: (listener, signal) => ask(listener, { want: 'read', ...beside(listener) }, signal),

    code,

    typeCode,

    /** Opens the form of a machine, or what the person has to do first. @param {import('./kanban-control.js').Machine} machine */
    open: (machine) => desk.open(machine, stopOf(machine.listener)),

    /** Asks a machine with the code that is typed. @type {SealedActs['again']} */
    async again(listener) {
      const kind = cardOf(listener)?.kind;
      if ((kind === 'closed' || kind === 'unheard') && enter(listener)) {
        await desk.again(listener);
      }
    },

    /** @type {SealedActs['close']} */
    close(listener) {
      leave(listener);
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
