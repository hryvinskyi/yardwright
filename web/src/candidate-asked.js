// @ts-check
/**
 * What a page asked of a machine about its candidates: whether it is the same wish once more, what came of it, and
 * how that stands for whoever waits for it. Pure: nothing here asks or draws.
 */

import { refusedWords } from './candidate-words.js';
import { refusalText } from './kanban-outcomes.js';
import { tr } from './translate.js';

/** @typedef {import('./candidate-answers.js').CandidateAnswer} CandidateAnswer */
/** @typedef {import('./candidate-answers.js').Here} Here */
/** @typedef {import('./candidate-rows.js').Ask} Ask */
/** @typedef {import('./candidate-rows.js').Want} Want */
/** @typedef {import('./candidate-rows.js').Wanted} Wanted */
/** @typedef {import('./machine-ask.js').Heard<CandidateAnswer>} Heard */

/**
 * How something that was asked for stands for whoever waits for it. `isOfNames` says that it was refused for the name
 * of a branch.
 * @typedef {{ is: 'nothing' | 'going' } | { is: 'begun', key: string } | { is: 'refused', why: string, isOfNames: boolean } | { is: 'unknown', why: string }} Progress
 */

/** What is wished, under whatever key and for whatever candidate. @param {Wanted | Want} want */
const wishOf = (want) => JSON.stringify({ ...want, key: undefined, candidate: undefined });

/** @param {Wanted} one @param {Want} other */
export const isSameWish = (one, other) => wishOf(one) === wishOf(other);

/** A wish under its key. @param {Want} want @param {string | null} candidate @param {() => string} newKey @returns {Wanted} */
export function wantedOf(want, candidate, newKey) {
  if (want.do === 'stop') {
    return want;
  }
  return want.do === 'check' ? { ...want, key: newKey() } : { ...want, key: newKey(), candidate: candidate ?? '' };
}

/** Why the server passed nothing on. @param {Extract<Heard, { kind: 'refused' }>} refusal @param {boolean} isOfNames */
function unpassed(refusal, isOfNames) {
  if (isOfNames) {
    return tr('One of these names is no name of a branch.');
  }
  return refusal.code === 'nobody_listens' ? tr('No checkout listens there now.') : refusalText(refusal);
}

/**
 * What came of something that was asked for.
 * @param {Heard} heard
 * @param {{ want: Wanted, host: string, wasSent: boolean }} asked `wasSent`: whether it may have been heard of before
 * @returns {Partial<Ask>}
 */
export function cameOf(heard, { want, host, wasSent }) {
  if (heard.kind === 'refused') {
    // The names are the only words in a check that a person wrote.
    const isOfNames = heard.code === 'invalid_request' && want.do === 'check' && want.changes !== 'listed';
    return wasSent ? { standing: 'silent' } : { standing: 'refused', why: unpassed(heard, isOfNames), isOfNames };
  }
  if (heard.kind !== 'answered') {
    return { standing: 'silent' };
  }
  const { answer } = heard;
  if (answer.kind === 'refused') {
    return { standing: 'refused', why: refusedWords(answer.why, host) };
  }
  return answer.kind === 'here' || answer.kind === 'report' ? { standing: 'silent' } : { standing: 'began', isSettled: answer.kind === 'over' };
}

/** Whether a place tells no more of what goes on there, so that nothing is waited for. @param {import('./candidate-desk.js').Seat['standing']} standing */
export const tellsNoMore = (standing) => standing === 'silent' || standing === 'refused';

/** @param {Here} here @param {string} key */
const isRunning = ({ processes }, key) => processes.some((process) => process.key === key && process.state.kind === 'runs');

/**
 * What was asked of a place, settled by what is there now.
 * @template {Ask} A
 * @param {A} ask
 * @param {Here} here
 * @param {ReadonlySet<string>} begun the asks that the machine had begun before it was looked at
 * @returns {A}
 */
export function settledBy(ask, here, begun) {
  if (ask.isSettled || ask.standing === 'refused' || ask.standing === 'sending') {
    return ask;
  }
  const isThere = ask.want.do === 'stop'
    ? !isRunning(here, ask.want.key)
    : begun.has(ask.id) || here.processes.some(({ key }) => key === ask.want.key);
  return isThere ? { ...ask, standing: 'began', isSettled: true } : ask;
}

/**
 * How an ask stands for whoever waits for it. What the machine has begun is waited for until the place shows it, or
 * says nothing.
 * @param {Ask | undefined} ask
 * @param {{ standing: import('./candidate-desk.js').Seat['standing'], listens: boolean, host: string }} place `listens`: whether a
 *   checkout listens there
 * @returns {Progress}
 */
export function progressOf(ask, { standing, listens, host }) {
  if (ask === undefined) {
    return { is: 'nothing' };
  }
  const isShown = ask.isSettled || tellsNoMore(standing);
  const unknown = listens
    ? tr('It is not known whether {host} began it. Send it again as it is: it is begun once.', { host })
    : tr('It is not known whether {host} began it, and no checkout listens there now. Once one does, send it again as it is: it is begun once.', { host });
  return {
    sending: { is: /** @type {const} */ ('going') },
    began: isShown ? { is: /** @type {const} */ ('begun'), key: ask.want.key } : { is: /** @type {const} */ ('going') },
    silent: { is: /** @type {const} */ ('unknown'), why: unknown },
    refused: { is: /** @type {const} */ ('refused'), why: ask.why ?? '', isOfNames: ask.isOfNames },
  }[ask.standing];
}
