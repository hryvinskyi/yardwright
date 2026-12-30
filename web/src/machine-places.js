// @ts-check
/**
 * Where each machine of the person stands, as seen from this browser: on this computer, or on another one that
 * is reached over SSH. A page cannot find that out, so the person says it, once for all checkouts of a machine.
 */

import { keptText } from './kept-choice.js';
import { isRecord } from './shape.js';
import { readSshName, sshText } from './ssh-name.js';

/** @typedef {import('./ssh-name.js').SshName} SshName */

/**
 * @typedef {object} MachinePlaces
 * @property {(machine: string) => SshName | null} at the name another computer is reached by; `null` for this
 *   one, which every machine is on until the person says otherwise
 * @property {(machine: string, at: SshName | null) => boolean} put answers whether the browser could keep it
 * @property {(listener: () => void) => () => void} subscribe
 */

/** What is kept, by the ids of the machines. @param {string | null} text @returns {[string, unknown][]} */
function entriesIn(text) {
  try {
    const kept = JSON.parse(text ?? '{}');
    return isRecord(kept) ? Object.entries(kept) : [];
  } catch {
    return [];
  }
}

/** @param {Window} win @returns {MachinePlaces} */
export function machinePlaces(win) {
  const { read, keep, subscribe } = keptText(win, 'yw.machine-places');
  return {
    at(machine) {
      const [, name] = entriesIn(read()).find(([id]) => id === machine) ?? [];
      return typeof name === 'string' ? readSshName(name) : null;
    },
    put(machine, at) {
      const others = entriesIn(read()).filter(([id]) => id !== machine);
      return keep(JSON.stringify(Object.fromEntries(at === null ? others : [...others, [machine, sshText(at)]])));
    },
    subscribe,
  };
}
