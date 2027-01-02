// @ts-check
/**
 * What is said in a row of a candidate beside how it stands: how something ended, and what this page asked for. Pure.
 */

import { tr } from './translate.js';

/** @typedef {import('./candidate-answers.js').Process} Process */
/** @typedef {import('./candidate-answers.js').ProcessKind} ProcessKind */
/** @typedef {import('./candidate-rows.js').Ask} Ask */

/**
 * Something that is said in a row.
 * @typedef {object} Note
 * @property {string} lead the page's words
 * @property {string | null} words the machine's own, behind them
 * @property {string | null} repeats the ask that can be sent again
 * @property {string | null} putsAway the key of the process whose end is taken away
 * @property {string | null} drops the ask that is taken away
 */

/** What did not come of it, by its kind. @type {Readonly<Record<ProcessKind, string>>} */
export const NOT_DONE = Object.freeze({
  check: tr('It was not checked:'),
  again: tr('It was not checked:'),
  propose: tr('It was not proposed:'),
  publish: tr('It was not published:'),
  tell: tr('Its items were not told:'),
  remove: tr('It was not removed:'),
});

/** The code of what a person stopped. */
const STOPPED = 'stopped';

/** @param {Process | null} process */
export const wasStopped = (process) => process?.state.kind === 'refused' && process.state.said.code === STOPPED;

/** @param {string} lead @param {string | null} words @param {Partial<Note>} [can] @returns {Note} */
export const note = (lead, words, can = {}) => ({ lead, words, repeats: null, putsAway: null, drops: null, ...can });

/** What is said of something that ended. @param {Process} process @param {string} notDone @returns {readonly Note[]} */
export function endOf({ key, kind, state }, notDone) {
  const putsAway = key;
  if (state.kind === 'refused') {
    return state.said.code === STOPPED ? [] : [note(notDone, state.said.words, { putsAway })];
  }
  if (state.kind === 'unsure') {
    return [state.said === null
      ? note(tr('Nobody knows what came of it: its process is gone.'), null, { putsAway })
      : note(tr('Nobody knows what came of it:'), state.said.words, { putsAway })];
  }
  return state.kind === 'done' && kind === 'tell' ? [note(tr('Its items were told.'), null, { putsAway })] : [];
}

/** What is said of something this page asked for. @param {Ask} ask @param {string} host @returns {readonly Note[]} */
export function askNotes({ id, want, standing, why, isSettled }, host) {
  if (isSettled) {
    return [];
  }
  if (standing === 'sending') {
    return [note(tr('Asking {host}…', { host }), null)];
  }
  if (standing === 'silent') {
    const lead = want.do === 'stop' ? tr('It is not known whether {host} ends it.', { host }) : tr('It is not known whether {host} began it.', { host });
    return [note(lead, null, { repeats: id })];
  }
  return standing === 'refused' ? [note(why ?? '', null, { drops: id })] : [];
}
