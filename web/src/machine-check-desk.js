// @ts-check
/** What the person's machines found when they looked themselves over, for as long as the person looks at it. */

import { machineCodes } from './machine-codes.js';
import { parseCheckAnswer } from './machine-check.js';
import { unheardOf } from './machine-form-desk.js';
import { askingWithCode } from './machine-with-code.js';

/** @typedef {import('./kanban-control.js').Machine} Machine */

/**
 * What a card is at: its machine looks itself over; it told nothing, or shows nothing without its code; or
 * what it found.
 * @typedef {{ kind: 'reading' }
 *   | { kind: 'unheard', why: import('./machine-form-desk.js').Unheard }
 *   | { kind: 'closed', why: import('./machine-with-code.js').Locked | 'not_understood' }
 *   | { kind: 'found', parts: readonly import('./machine-check.js').CheckedPart[] }} Card
 */

/** @typedef {ReturnType<typeof checkDesk>} CheckDesk */

/**
 * @template H
 * @param {Omit<import('./machine-with-code.js').CodeDeps<H>, 'codes'> & {
 *   codes?: import('./machine-codes.js').MachineCodes,
 *   onSignedOut: () => void,
 * }} deps
 */
export function checkDesk({ codes = machineCodes(), onSignedOut, ...deps }) {
  const { onChange } = deps;
  const { stopOf, enter, learn, leave, ask, code, typeCode } = askingWithCode({ ...deps, codes, about: 'check', parse: parseCheckAnswer });
  /** What is open, by the checkout. @type {Map<string, { machine: Machine, card: Card, asking: AbortController }>} */
  const opened = new Map();

  /** @param {string} listener @param {Card} card */
  const set = (listener, card) => {
    const open = opened.get(listener);
    if (open !== undefined) {
      opened.set(listener, { ...open, card });
      onChange();
    }
  };

  /** @param {string} listener @param {AbortSignal} signal */
  const look = async (listener, signal) => {
    set(listener, { kind: 'reading' });
    const heard = await ask(listener, {}, signal);
    if (heard.kind === 'given-up' || signal.aborted) {
      return;
    }
    if (heard.kind === 'signed-out') {
      onSignedOut();
    }
    if (heard.kind === 'answered') {
      learn(listener, heard.answer.kind === 'closed' ? heard.answer.why : null);
    }
    set(listener, heard.kind === 'answered' ? heard.answer : { kind: 'unheard', why: unheardOf(heard) });
  };

  return {
    /** What is open, in the order it was opened. @returns {readonly { machine: Machine, card: Card }[]} */
    opened: () => [...opened.values()],

    /** Has a machine look itself over, or says what the person has to do first. @param {Machine} machine */
    async open(machine) {
      const { listener } = machine;
      if (opened.has(listener)) {
        return;
      }
      const why = stopOf(listener);
      const asking = new AbortController();
      opened.set(listener, { machine, card: why === null ? { kind: 'reading' } : { kind: 'closed', why }, asking });
      if (why === null) {
        await look(listener, asking.signal);
      } else {
        onChange();
      }
    },

    /** Has it look once more, with the code that is typed where it needs one. @param {string} listener */
    async again(listener) {
      const open = opened.get(listener);
      if (open !== undefined && open.card.kind !== 'reading' && (stopOf(listener) === null || enter(listener))) {
        await look(listener, open.asking.signal);
      }
    },

    /** @param {string} listener */
    close(listener) {
      leave(listener);
      opened.get(listener)?.asking.abort();
      opened.delete(listener);
      onChange();
    },

    code,

    typeCode,

    /** Asks nothing more. */
    stop() {
      for (const { asking } of opened.values()) {
        asking.abort();
      }
      opened.clear();
    },
  };
}
