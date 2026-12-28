// @ts-check
/**
 * What can be said to the agent of a run, and what can be done about the words that wait to be heard.
 * Pure: nothing here reads or draws.
 */

/** @typedef {import('./kanban-whose.js').RunClaim} RunClaim */

/** The most characters that are said at once. */
export const LONGEST = 8000;

/**
 * What a person can do about saying something: write it, change or take back what waits, only take it
 * back while the agent asks, have a run that rests go on with it, wait until it is heard, put away what a
 * run that is over never heard, or nothing, while the agent asks, once the run is over, and once it is
 * gone: it waits for its person and goes on only under its claim, which stands no longer.
 * @typedef {'write' | 'waits' | 'held' | 'rests' | 'taken' | 'unheard' | 'gone' | 'asks' | 'over'} Room
 */

/** The rooms of words that wait. @typedef {Exclude<Room, 'write' | 'asks' | 'over'>} RoomOfWords */

/** The rooms while nothing waits. @typedef {'write' | 'asks' | 'gone' | 'over'} RoomToSay */

/** Whether an agent will never hear what it did not hear yet. @param {Room} room */
export const isTooLate = (room) => room === 'unheard' || room === 'gone' || room === 'over';

/**
 * Whether a run waits for its person and cannot go on any more. One that left its pull request to them
 * needs the claim it worked under; one that asks something claims the item again with its answer, unless
 * the item is closed.
 * @param {import('./kanban-runs.js').Standing} standing
 * @param {RunClaim} claim
 * @returns {boolean}
 */
const isGone = ({ state }, claim) => (state === 'waiting_for_person' && claim !== 'stands')
  || (state === 'waiting_for_answer' && claim === 'closed');

/**
 * What there is to do while nothing waits. An agent that waits for an answer hears that and nothing else.
 * @param {Pick<import('./kanban-item.js').Run, 'standing' | 'ended'>} run
 * @param {RunClaim} claim
 * @returns {RoomToSay}
 */
export function roomToSay({ standing, ended }, claim) {
  if (ended !== null) {
    return 'over';
  }
  if (isGone(standing, claim)) {
    return 'gone';
  }
  return standing.state === 'waiting_for_answer' ? 'asks' : 'write';
}

/**
 * What there is to do about words that wait to be heard.
 * @param {Pick<import('./kanban-item.js').Run, 'standing' | 'ended'>} run
 * @param {Pick<import('./kanban-steps.js').WaitingWords, 'taken'>} words
 * @param {RunClaim} claim
 * @returns {RoomOfWords}
 */
export function roomOfWords({ standing, ended }, { taken }, claim) {
  if (ended !== null) {
    return 'unheard';
  }
  if (taken) {
    return 'taken';
  }
  if (isGone(standing, claim)) {
    return 'gone';
  }
  if (standing.state === 'waiting_for_answer') {
    return 'held';
  }
  return standing.state === 'waiting_for_person' ? 'rests' : 'waits';
}

/**
 * Whether what was typed changes the words that wait.
 * @param {import('./kanban-filled.js').Filled} typed
 * @param {Pick<import('./kanban-steps.js').WaitingWords, 'key' | 'text'>} words
 * @returns {boolean}
 */
export const isChangeOf = (typed, { key, text }) => typed.text('instead_of') === key && !['', text].includes(typed.text('text'));

/**
 * What was typed and is not among the words that wait: neither those words, nor how they are being
 * changed.
 * @param {import('./kanban-filled.js').Filled} typed
 * @param {Pick<import('./kanban-steps.js').WaitingWords, 'key' | 'text'> | null} words
 * @returns {string} `''` when there is none
 */
export function typedBeside(typed, words) {
  const text = typed.text('text');
  return words !== null && (text === words.text || typed.text('instead_of') === words.key) ? '' : text;
}

/**
 * What the form begins with: what was typed into it, after the words it changes when it was typed
 * beside them.
 * @param {import('./kanban-filled.js').Filled} typed
 * @param {Pick<import('./kanban-steps.js').WaitingWords, 'key' | 'text'> | null} words the words it changes
 * @returns {string}
 */
export function startOf(typed, words) {
  const beside = typedBeside(typed, words);
  return words === null || beside === '' ? typed.text('text') || words?.text || '' : `${words.text}\n\n${beside}`;
}
