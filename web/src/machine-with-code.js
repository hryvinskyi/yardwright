// @ts-check
/**
 * Asking a machine what it shows to whoever has the code of its terminal. The person types that first. The
 * code goes to nobody: everything asked of the machine is sealed with it. Once it opened something it is
 * kept while the page is; one that opened nothing goes with what was open for the machine.
 */

import { NO_CODE } from './machine-codes.js';
import { askSealed } from './machine-sealed.js';

/**
 * Why there is nothing to show, whatever was asked for: the browser seals nothing on this page; the person
 * typed no code yet; or the machine opened nothing, or was understood in no way.
 * @typedef {'insecure' | 'no_code' | import('./machine-sealed.js').Unread['why']} Locked
 */

/**
 * What it takes to ask with a code.
 * @template H
 * @typedef {object} CodeDeps
 * @property {import('./kanban-gateway.js').KanbanGateway['send']} send
 * @property {import('./kanban-gateway.js').KanbanGateway['sealed']} sealed
 * @property {ReturnType<typeof import('./machine-seal.js').sealing> | null} sealing `null` where the browser seals nothing
 * @property {import('./machine-codes.js').MachineCodes} codes
 * @property {import('./coalesce.js').Timer<H>} timer
 * @property {() => void} onChange
 */

/**
 * What the field of a code asks of the desk it is for.
 * @typedef {object} CodeActs
 * @property {(listener: string) => Pick<import('./machine-codes.js').Code, 'typed' | 'refused'>} code
 * @property {(listener: string, typed: string) => void} typeCode
 * @property {(listener: string) => Promise<void>} again
 * @property {(listener: string) => void} close
 */

/**
 * @template H
 * @template A
 * @param {Pick<CodeDeps<H>, 'send' | 'sealed' | 'sealing' | 'codes' | 'timer' | 'onChange'> & {
 *   about: string,
 *   parse: (opened: unknown) => A,
 * }} deps `about` is what the machine is asked about
 */
export function askingWithCode({ about, parse, send, sealed, sealing, codes, timer, onChange }) {
  return {
    /** Why a machine is not asked before the person does something about it; `null` when it can be. @param {string} listener @returns {'insecure' | 'no_code' | null} */
    stopOf: (listener) => (sealing === null ? 'insecure' : codes.of(listener).opens ? null : 'no_code'),

    /** Takes what the person typed for a code; whether it is one. @param {string} listener */
    enter(listener) {
      const signs = sealing?.codeOf(codes.of(listener).typed.trim()) ?? null;
      codes.set(listener, { signs, refused: signs === null ? { why: 'no_code' } : null });
      if (signs === null) {
        onChange();
      }
      return signs !== null;
    },

    /** Keeps what an answer tells of the code it was asked with. @param {string} listener @param {string | null} why why the machine showed nothing */
    learn(listener, why) {
      if (why === 'not_opened') {
        codes.set(listener, codes.of(listener).opens ? { ...NO_CODE, refused: { why: 'restarted' } } : { refused: { why: 'not_opened' } });
      } else if (why !== 'commands' && why !== 'no_code') {
        codes.set(listener, { opens: true });
      }
    },

    /** Forgets a code that opened nothing. @param {string} listener */
    leave(listener) {
      if (!codes.of(listener).opens) {
        codes.forget(listener);
      }
    },

    /**
     * Asks a machine with its code, and judges that code by nothing.
     * @param {string} listener
     * @param {Readonly<Record<string, unknown>>} wants
     * @param {AbortSignal} signal
     * @returns {Promise<import('./machine-ask.js').Heard<A | { kind: 'closed', why: Locked }>>}
     */
    async ask(listener, wants, signal) {
      const { signs } = codes.of(listener);
      return sealing === null || signs === null
        ? { kind: 'answered', answer: { kind: 'closed', why: 'no_code' } }
        : askSealed({ send, sealed, timer, open: () => sealing.open(signs, listener), parse }, listener, { about, ...wants }, signal);
    },

    /** The code of a machine as it is typed, and why it opened nothing. @type {CodeActs['code']} */
    code(listener) {
      const { typed, refused } = codes.of(listener);
      return { typed, refused };
    },

    /** @type {CodeActs['typeCode']} */
    typeCode(listener, typed) {
      codes.set(listener, { typed });
      onChange();
    },
  };
}
