// @ts-check
/**
 * What is said of a run that went back or waits to: where it goes, what of its files, when that happens,
 * and why its machine did not have it go back. Pure.
 */

import { isHeldUp, isLeftLying, isWithPeople } from './kanban-runs.js';
import { turnAt } from './kanban-turns.js';
import { APART, FULL_OF_SESSIONS, UNKNOWN_WHY, filesWords, goingBackWords, whereWords } from './kanban-wishes.js';
import { tr, trWith } from './translate.js';

/** @typedef {import('./kanban-turns.js').Place} Place */
/** @typedef {import('./kanban-steps.js').StepText} StepText */

/** The most characters of an answer that a place is told by. */
const BEGINNING = 120;

/**
 * How a text begins: its first line, or as much of a long one as tells it from others; `''` for no text.
 * @param {StepText | null | undefined} text
 * @returns {string}
 */
export function beginningOf(text) {
  const line = text?.start.trim().split('\n')[0]?.trim() ?? '';
  const letters = Array.from(line);
  return letters.length > BEGINNING ? `${letters.slice(0, BEGINNING).join('').trimEnd()}…` : line;
}

/**
 * How the answer that a place stands after begins, as far as the steps that are read hold it.
 * @param {import('./kanban-turns.js').Turns} run
 * @param {Place} place
 * @param {readonly import('./kanban-steps.js').Step[]} steps
 * @returns {string}
 */
export function answerAt(run, place, steps) {
  const turn = turnAt(run, place);
  const body = turn === null ? undefined : steps.find((step) => step.turn === turn.number)?.body;
  return beginningOf(body?.kind === 'said' ? body.text : null);
}

/**
 * Where words that wait have the run go back to, and what tells that place from the others: the moment, and
 * how the answer begins. Without the moment the run does not name the place any more.
 * @param {import('./kanban-turns.js').GoingBack} back
 * @param {import('./kanban-turns.js').Turns} run
 * @param {readonly import('./kanban-steps.js').Step[]} steps
 * @param {(at: Date) => import('./preact.js').ComponentChildren} drawn the moment as it is shown
 * @returns {import('./preact.js').ComponentChildren[]} the sentence, in pieces
 */
export function waitingWords(back, run, steps, drawn) {
  const { to, files } = back;
  const at = to === null ? null : (to.kind === 'turn' ? run.turns : run.returns).find(({ number }) => number === to.number)?.at ?? null;
  if (to === null || at === null) {
    return [goingBackWords(back)];
  }
  const said = { time: drawn(at), files: filesWords(files) };
  if (to.kind === 'return') {
    return trWith('Going back to where it was before you went back at {time}, {files}.', said);
  }
  const begins = answerAt(run, to, steps);
  return begins === ''
    ? trWith('Going back to the answer of {time}, {files}.', said)
    : trWith('Going back to the answer of {time} “{begins}”, {files}.', { ...said, begins });
}

/** @type {Readonly<Record<import('./kanban-steps.js').FilesThen, string>>} */
const FILES = Object.freeze({
  brought: tr('With its files.'),
  same: tr('The files were the same already.'),
  kept: tr('Without its files.'),
});

/**
 * That a run went back.
 * @param {Pick<Extract<import('./kanban-steps.js').StepBody, { kind: 'went_back' }>, 'to' | 'files' | 'reply'>} went
 * @returns {{ name: string, begins: string, files: string }} `begins` is how the answer begins that it went to
 */
export const wentBackWords = ({ to, files, reply }) => ({
  name: tr('You went back to {where}', { where: whereWords(to) }),
  begins: beginningOf(reply),
  files: FILES[files],
});

/**
 * When a run that can be told something goes back, and whether that has to be asked for in the same press:
 * a pull request that waits for its person hears nothing until they have the run go on.
 * @param {Pick<import('./kanban-item.js').Run, 'standing'>} run
 * @param {import('./kanban-runs.js').Tended} tended
 * @returns {'at once' | 'once it goes on' | 'after this'}
 */
export function whenBack({ standing }, tended) {
  if (isWithPeople(standing)) {
    return 'at once';
  }
  return isHeldUp(standing) || isLeftLying(standing, tended) ? 'once it goes on' : 'after this';
}

/** What is said of a run that stands still. */
const STANDS_STILL = tr('The run stands still now. It goes back once you have it go on.');

/** What the form says of when the run goes back. @type {Readonly<Record<ReturnType<typeof whenBack>, string>>} */
export const WHEN = Object.freeze({
  'at once': tr('Sending this also has the run go on.'),
  'once it goes on': STANDS_STILL,
  'after this': tr('The run goes back once it is done with what it does now. What it does until then is set aside too.'),
});

/**
 * What becomes of words to go back by, by what there is to do about them.
 * @type {Readonly<Record<import('./kanban-words.js').RoomOfWords, (when: ReturnType<typeof whenBack>) => string>>}
 */
export const BACK_BECOMES = Object.freeze({
  waits: (when) => (when === 'after this' ? tr('The run goes back once it is done with what it does now.') : STANDS_STILL),
  held: () => tr('The agent asked you something. The run goes back after it has your answer.'),
  rests: () => tr('The run goes back once you have it go on.'),
  taken: () => tr('The run is given it now.'),
  unheard: () => tr('The run ended before it went back.'),
  gone: () => tr('The run has no claim on the item any more, so it does not go back.'),
});

/** What is done where only the files are in the way. */
/**
 * Where a person reads which file it is: no name of a file goes to the server.
 * @param {string} run
 */
const namedThere = (run) => tr('On that machine, yw run log {run} names it.', { run });

/**
 * Why a machine did not have a run go back, and what to do. A return is not chosen anew in words that wait:
 * they are taken back, and another one is asked for.
 * @type {Readonly<Record<import('./kanban-wishes.js').WhyPutOff, (run: string) => string>>}
 */
export const BACK_PUT_OFF = Object.freeze({
  file_in_the_way: (run) => tr('A file that git does not keep lies where one of the files goes, so nothing was changed. {named} Move it away, or take this back and go back without the files.', { named: namedThere(run) }),
  submodule_moved: (run) => tr('A submodule was at another commit there or holds changes of its own, and its files do not move with the rest, so nothing was changed. {named} Take this back, and go back without the files.', { named: namedThere(run) }),
  tree_locked: (run) => tr('A git works in the worktree of the run, or one that was killed there left its lock, so nothing was changed. {named} Remove the lock once no git works there, or take this back.', { named: namedThere(run) }),
  commit_gone: () => tr('The commit that held those files is not on this machine any more. Take this back, and go back without the files.'),
  others_came_in: () => tr('Work of others came into the branch, or its base was written anew, and that would be lost if the files came back. Take this back, and go back without the files.'),
  no_agents: () => tr('The agents that would go on from there are not on this machine any more. Take this back, and choose another answer.'),
  not_ready: () => tr('The agents that would go on from there cannot work on this machine now: their program is not ready there. Get it ready, or take this back.'),
  too_many_sessions: () => tr('{full}, and from there a new one would begin. Take this back, and choose the last answer of a session.', { full: FULL_OF_SESSIONS }),
  branches_apart: () => `${APART} ${tr('Take this back, and tell the agent what to work on. Then go back.')}`,
  other: () => `${UNKNOWN_WHY} ${tr('Take it back, and go back again.')}`,
});
