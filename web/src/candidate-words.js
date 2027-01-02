// @ts-check
/** Why a machine did not do what it was asked about its candidates. */

import { tr } from './translate.js';

/** @typedef {import('./candidate-answers.js').Refusal} Refusal */

/** @type {Readonly<Record<Exclude<Refusal['is'], 'not_started' | 'unreadable'>, (host: string) => string>>} */
const WHY = Object.freeze({
  no_record: (host) => tr('{host} keeps nothing of this candidate any more.', { host }),
  no_scenario: () => tr('The file of the checkout names this scenario no more.'),
  not_among_them: () => tr('One of these changes is not in this candidate.'),
  runs: () => tr('Something is at work on the candidates there. Wait for its end.'),
  too_late: (host) => tr('{host} heard of it too late, and began nothing.', { host }),
  not_from_browser: () => tr('The file of the checkout does not let it be published from the browser.'),
});

/** @param {Refusal} refusal @param {string} host */
export function refusedWords(refusal, host) {
  if (refusal.is === 'not_started') {
    return tr('{host} could not begin it: {why}', { host, why: refusal.words });
  }
  return refusal.is === 'unreadable' ? tr('{host} cannot read it: {why}', { host, why: refusal.words }) : WHY[refusal.is](host);
}
