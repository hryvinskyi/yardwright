// @ts-check
/**
 * Where a person reads and changes the commands of their machines. A machine shows them to whoever has the
 * code of its terminal, so the person types that first. The code stands in the memory of this page alone
 * and goes to nobody: everything asked of the machine is sealed with it. Once it opened the commands it is
 * kept while the page is; one that opened nothing goes with the form.
 */

import { formDesk } from './machine-form-desk.js';
import { asksNothing, formOf, placeOf, stopOf, wantedOf } from './machine-commands-form.js';
import { fileSays, movedTo } from './machine-commands-moved.js';
import { faultSaid } from './machine-commands-words.js';
import { parseCommandsAnswer } from './machine-commands.js';
import { askSealed } from './machine-sealed.js';

/** @typedef {import('./machine-commands.js').Refusal} Refusal */
/** @typedef {import('./machine-commands-form.js').CommandsForm} CommandsForm */

/**
 * Why there is nothing to show: the browser seals nothing on this page; the person typed no code yet; or
 * what the machine said of itself, or this page of what it said.
 * @typedef {'insecure' | 'no_code' | import('./machine-commands.js').NotShown | import('./machine-sealed.js').Unread['why']} Closed
 */

/** Runs are in the way, or the file is a link or could not be written. @typedef {Extract<Refusal, { is: 'runs_at_work' | 'linked' | 'not_written' }>} InTheWay */

/** @typedef {import('./machine-form-desk.js').Unsaved<Closed, InTheWay>} Unsaved */

/** @typedef {import('./machine-form-desk.js').Card<CommandsForm, Closed, InTheWay>} Card */

/**
 * Why a code opened nothing: it is none; the machine has another; or the machine had this one, so the
 * command there was started again since.
 * @typedef {{ why: 'no_code' | 'not_opened' | 'restarted' }} CodeRefused
 */

/**
 * The code of a machine: what is typed; its signs, `null` before it was sent; and whether it opened
 * something.
 * @typedef {{ typed: string, signs: string | null, opens: boolean, refused: CodeRefused | null }} Code
 */

/** @type {Readonly<Code>} */
const NO_CODE = Object.freeze({ typed: '', signs: null, opens: false, refused: null });

/** @type {import('./machine-form-desk.js').FormRules<import('./machine-commands.js').Standing, import('./machine-commands-form.js').TypedParts, Closed, Exclude<Refusal, { is: 'changed' }>, InTheWay>} */
const RULES = Object.freeze({
  formOf,
  wantedOf,
  asksNothing,
  stopOf: (form) => {
    const stop = stopOf(form);
    return stop === null ? null : { place: stop.place, why: faultSaid(stop.part, stop.place, stop.fault) };
  },
  movedTo,
  hasRest: (form) => fileSays(form).size > 0,
  refused: ({ typed }, refusal) => {
    if (refusal.is !== 'field') {
      return refusal;
    }
    const place = placeOf(typed, refusal.place);
    return { is: 'field', place, why: faultSaid(refusal.place.part, place, refusal.why) };
  },
  misfit: () => null,
  givesUp: (key) => ({ gives_up: key }),
  // The first two come without a seal: whoever has the token of the member can write them, or a listener that
  // was started again since the change was made.
  isUnsettled: (why) => why === 'not_opened' || why === 'commands' || why === 'unread',
  // What the person agreed to was the change as it stood then.
  endsTyped: ({ is }) => is === 'runs_at_work',
});

/**
 * @template H
 * @typedef {object} CommandsDeskDeps
 * @property {import('./kanban-gateway.js').KanbanGateway['send']} send
 * @property {import('./kanban-gateway.js').KanbanGateway['sealed']} sealed
 * @property {ReturnType<typeof import('./machine-seal.js').sealing> | null} sealing `null` where the browser seals nothing
 * @property {import('./coalesce.js').Timer<H>} timer
 * @property {() => string} newKey a name nobody else gives to a change
 * @property {() => void} onChange
 * @property {() => void} onSaved
 * @property {() => void} onSignedOut
 */

/** @typedef {ReturnType<typeof commandsDesk>} CommandsDesk */

/**
 * @template H
 * @param {CommandsDeskDeps<H>} deps
 */
export function commandsDesk({ send, sealed, sealing, timer, onChange, ...kept }) {
  /** The codes, by the checkout. @type {Map<string, Code>} */
  const codes = new Map();

  /** @param {string} listener */
  const codeOf = (listener) => codes.get(listener) ?? NO_CODE;

  /** @param {string} listener @param {Partial<Code>} change */
  const setCode = (listener, change) => {
    codes.set(listener, { ...codeOf(listener), ...change });
  };

  /** Takes what the person typed for a code; whether it is one. @param {string} listener */
  const enter = (listener) => {
    const signs = sealing?.codeOf(codeOf(listener).typed.trim()) ?? null;
    setCode(listener, { signs, refused: signs === null ? { why: 'no_code' } : null });
    if (signs === null) {
      onChange();
    }
    return signs !== null;
  };

  /** Keeps what an answer tells of the code it was asked with. @param {string} listener @param {Closed | null} why why the machine showed nothing */
  const learn = (listener, why) => {
    if (why === 'not_opened') {
      setCode(listener, codeOf(listener).opens ? { ...NO_CODE, refused: { why: 'restarted' } } : { refused: { why } });
    } else if (why !== 'commands') {
      setCode(listener, { opens: true });
    }
  };

  const desk = formDesk({
    ...kept,
    onChange,
    rules: RULES,
    ask: async (listener, wants, signal) => {
      const { signs } = codeOf(listener);
      if (sealing === null || signs === null) {
        return { kind: 'answered', answer: { kind: 'closed', why: /** @type {const} */ ('no_code') } };
      }
      const heard = await askSealed({
        send, sealed, timer, open: () => sealing.open(signs, listener), parse: parseCommandsAnswer,
      }, listener, { about: 'commands', ...wants }, signal);
      if (heard.kind === 'answered') {
        learn(listener, heard.answer.kind === 'closed' ? heard.answer.why : null);
      }
      return heard;
    },
  });

  /** What is open for a machine. @param {string} listener */
  const cardOf = (listener) => desk.opened().find(({ machine }) => machine.listener === listener)?.card ?? null;

  return {
    ...desk,

    /** The code of a machine as it is typed, and why it opened nothing. @param {string} listener @returns {Pick<Code, 'typed' | 'refused'>} */
    code: (listener) => {
      const { typed, refused } = codeOf(listener);
      return { typed, refused };
    },

    /** @param {string} listener @param {string} typed */
    typeCode(listener, typed) {
      setCode(listener, { typed });
      onChange();
    },

    /** Opens the commands of a machine, or what the person has to do first. @param {import('./kanban-control.js').Machine} machine */
    open: (machine) => desk.open(machine, sealing === null ? 'insecure' : codeOf(machine.listener).opens ? null : 'no_code'),

    /** Asks a machine with the code that is typed. @param {string} listener */
    async again(listener) {
      const kind = cardOf(listener)?.kind;
      if ((kind === 'closed' || kind === 'unheard') && enter(listener)) {
        await desk.again(listener);
      }
    },

    /** @param {string} listener */
    close(listener) {
      if (!codeOf(listener).opens) {
        codes.delete(listener);
      }
      desk.close(listener);
    },

    /** Saves what was typed. Whether an earlier change was made the machine is asked with the code that is typed now. @param {string} listener */
    async save(listener) {
      const card = cardOf(listener);
      if (card?.kind === 'form' && card.unsaved?.is === 'unknown' && card.busy === null && !enter(listener)) {
        return;
      }
      await desk.save(listener);
    },

    /** Saves what was typed despite the runs that the person was shown. @param {string} listener */
    async saveAnyway(listener) {
      const card = cardOf(listener);
      if (card?.kind === 'form' && card.unsaved?.is === 'runs_at_work') {
        await desk.save(listener, { despite: card.unsaved.runs.map(({ run }) => run) });
      }
    },
  };
}
