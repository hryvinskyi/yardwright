// @ts-check
/** What goes on with the candidates of a checkout, for a person who is about to have it listen no more. */

import { tr } from './translate.js';

/** What is at work, each as its candidate is called, `null` where it has none yet. @typedef {{ checks: readonly (string | null)[], publications: readonly (string | null)[] }} AtWork */

/** @param {import('./candidate-answers.js').Here} here @returns {AtWork} */
export function candidatesAtWork({ kept, processes }) {
  const called = (/** @type {readonly import('./candidate-answers.js').ProcessKind[]} */ kinds) => processes
    .filter(({ kind, state }) => state.kind === 'runs' && kinds.includes(kind))
    .map(({ candidate }) => {
      const made = kept.find((one) => one.candidate === candidate);
      return made?.kind === 'read' ? tr('{name} for {recipient}', { name: made.name, recipient: made.recipient }) : null;
    });
  return { checks: called(['check', 'again']), publications: called(['publish']) };
}
