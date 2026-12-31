// @ts-check
/**
 * A managed run as the board shows it: where its machine last said it stands, parsed, and the words
 * for that. Why a run stopped is told to its holder alone, in the window of its item.
 */

import { count, flag, nullable, oneOf, record, text } from './shape.js';
import { tr } from './translate.js';

/**
 * @typedef {'preparing' | 'implementing' | 'checking' | 'rechecking' | 'reviewing' | 'publishing'
 *   | 'waiting_for_ci' | 'waiting_for_answer' | 'waiting_for_person'
 *   | 'merged' | 'rejected' | 'answered' | 'failed' | 'stopped'} RunState
 */

/**
 * Where a run stands.
 * @typedef {object} Standing
 * @property {RunState} state
 * @property {boolean} heldUp whether something other than the work stopped it, until a person has it
 *   go on
 * @property {number} round how many times its agent was given the work, the first time included
 * @property {{ passed: number, total: number } | null} checks how the checks ended when they last ran
 * @property {PipelinePlace | null} place the step of its pipeline it stands on, `null` where it has no
 *   pipeline of its own
 */

/**
 * The step of a pipeline a run stands on, counted from 1, and how many steps the pipeline has.
 * @typedef {{ step: string, number: number, of: number }} PipelinePlace
 */

/** The machine a run works on, as it names itself. @typedef {{ id: string, host: string }} RunMachine */

/**
 * What the machine of a run says of it: that some process carries it there, that none does and it
 * stands still, or nothing, because the machine does not listen or did not say which one it is.
 * @typedef {'carried' | 'resting' | 'unknown'} Tended
 */

/**
 * A state in words, drawn as a dot before them or as a tag around them.
 * @typedef {{ words: string, drawn: 'dot', tone: 'working' | 'review' | 'stale' }
 *   | { words: string, drawn: 'tag', tone: 'plain' | 'review' | 'warn' | 'bad' }} Label
 */

/** @type {Readonly<Record<RunState, Label>>} */
const LABELS = Object.freeze({
  preparing: { words: tr('Preparing'), drawn: 'dot', tone: 'working' },
  implementing: { words: tr('Implementing'), drawn: 'dot', tone: 'working' },
  checking: { words: tr('Checks are running'), drawn: 'dot', tone: 'working' },
  rechecking: { words: tr('Checks run again'), drawn: 'dot', tone: 'working' },
  waiting_for_ci: { words: tr('Waits for CI'), drawn: 'dot', tone: 'working' },
  reviewing: { words: tr('Agent review'), drawn: 'dot', tone: 'review' },
  publishing: { words: tr('Opening the pull request'), drawn: 'dot', tone: 'review' },
  waiting_for_answer: { words: tr('Waits for an answer'), drawn: 'tag', tone: 'warn' },
  waiting_for_person: { words: tr('Pull request to review'), drawn: 'tag', tone: 'review' },
  merged: { words: tr('Merged'), drawn: 'tag', tone: 'plain' },
  rejected: { words: tr('Pull request closed'), drawn: 'tag', tone: 'plain' },
  answered: { words: tr('Answered'), drawn: 'tag', tone: 'plain' },
  failed: { words: tr('Run failed'), drawn: 'tag', tone: 'bad' },
  stopped: { words: tr('Run stopped'), drawn: 'tag', tone: 'plain' },
});

/** @type {Label} */
const HELD_UP = Object.freeze({ words: tr('Held up by the machine'), drawn: 'tag', tone: 'warn' });

/** @type {Label} */
const RESTS = Object.freeze({ words: tr('Nothing works on it now'), drawn: 'tag', tone: 'warn' });

/** Work of which nothing was heard for long. @type {Label} */
export const SILENT = Object.freeze({ words: tr('Silent'), drawn: 'dot', tone: 'stale' });

/** The work of a run that told nothing of itself. @type {Label} */
export const UNTOLD = Object.freeze({ words: tr('Agents at work'), drawn: 'dot', tone: 'working' });

/** Work that goes on once a person decided about the hold on its item. @type {Label} */
export const UNDECIDED = Object.freeze({ words: tr('Waits for a decision'), drawn: 'tag', tone: 'warn' });

/** Work that is handed to QA. @type {Label} */
export const IN_QA = Object.freeze({ words: tr('Waits for QA'), drawn: 'tag', tone: 'plain' });

/** The states after which nothing more happens in a run. @type {ReadonlySet<RunState>} */
const OVER = new Set(/** @type {const} */ (['merged', 'rejected', 'answered', 'failed', 'stopped']));

/** The states in which the project's checks are at work. @type {ReadonlySet<RunState>} */
const JUDGING = new Set(/** @type {const} */ (['checking', 'rechecking']));

/** The states in which the run waits for a person. @type {ReadonlySet<RunState>} */
const WAITING = new Set(/** @type {const} */ (['waiting_for_answer', 'waiting_for_person']));

/** The states in which an agent works on the run. @type {ReadonlySet<RunState>} */
const AGENTS_WORK = new Set(/** @type {const} */ (['implementing', 'reviewing']));

/**
 * The states a run can be stopped in from elsewhere. While its pull request is being opened the work
 * may be on its way out already, and after that the work is people's.
 * @type {ReadonlySet<RunState>}
 */
const STOPPABLE = new Set(/** @type {const} */ ([
  'preparing', 'implementing', 'checking', 'rechecking', 'reviewing', 'waiting_for_ci', 'waiting_for_answer',
]));

/** Every state a run can be in. @type {readonly RunState[]} */
export const RUN_STATES = /** @type {RunState[]} */ (Object.keys(LABELS));

/** @type {import('./shape.js').Parse<PipelinePlace>} */
const pipelinePlace = (value, path) => {
  const { step, number, of } = record(value, path);
  return { step: text(step, `${path}.step`), number: count(number, `${path}.number`), of: count(of, `${path}.of`) };
};

/** @type {import('./shape.js').Parse<Standing>} */
export const standing = (value, path) => {
  const raw = record(value, path);
  return {
    state: oneOf(RUN_STATES)(raw.state, `${path}.state`),
    heldUp: flag(raw.held_up, `${path}.held_up`),
    round: count(raw.round, `${path}.round`),
    checks: nullable((tally, at) => {
      const { passed, total } = record(tally, at);
      return { passed: count(passed, `${at}.passed`), total: count(total, `${at}.total`) };
    })(raw.checks, `${path}.checks`),
    place: raw.pipeline === null ? null : pipelinePlace(raw.pipeline, `${path}.pipeline`),
  };
};

/** @type {import('./shape.js').Parse<RunMachine>} */
export const runMachine = (value, path) => {
  const raw = record(value, path);
  return { id: text(raw.id, `${path}.id`), host: text(raw.host, `${path}.host`) };
};

/**
 * Whether anything more happens in the run.
 * @param {Standing} run
 * @returns {boolean}
 */
export const isAtWork = ({ state }) => !OVER.has(state);

/**
 * Whether the run did its part, and its pull request waits for people.
 * @param {Standing} run
 * @returns {boolean}
 */
export const isWithPeople = ({ state, heldUp }) => state === 'waiting_for_person' && !heldUp;

/**
 * Whether the machine held the run up, and it goes on once a person has it do so.
 * @param {Standing} run
 * @returns {boolean}
 */
export const isHeldUp = (run) => run.heldUp && isAtWork(run);

/**
 * Whether the run goes on only once a person did something: an answer, a review, or the cause it was
 * held up for. That may take long, and its machine is silent meanwhile.
 * @param {Standing} run
 * @returns {boolean}
 */
export const waitsForPerson = (run) => WAITING.has(run.state) || isHeldUp(run);

/**
 * Whether an agent of the run is at work, and not a check, the tracker or a person.
 * @param {Standing} run
 * @param {Tended} [tended]
 * @returns {boolean}
 */
export const hasAgentAtWork = (run, tended = 'unknown') => AGENTS_WORK.has(run.state) && !isHeldUp(run) && tended !== 'resting';

/**
 * Whether a process is at the run: it has work left, waits for nobody, and its machine does not say that
 * nothing carries it.
 * @param {Standing} run
 * @param {Tended} tended
 * @returns {boolean}
 */
export const isDriven = (run, tended) => isAtWork(run) && !waitsForPerson(run) && tended !== 'resting';

/**
 * Whether the run can be stopped now.
 * @param {Standing} run
 * @returns {boolean}
 */
export const canStop = ({ state }) => STOPPABLE.has(state);

/**
 * Whether the run stands still until somebody has it go on: the machine held it up, or no process
 * carries it. One whose machine says nothing counts once its work went silent for long, unless it
 * waits for a person.
 * @param {{ standing: Standing, tended: Tended }} run
 * @param {boolean} silent whether nothing of its work was heard for long
 * @returns {boolean}
 */
export const canGoOn = ({ standing: run, tended }, silent) => isHeldUp(run)
  || (isAtWork(run) && !isWithPeople(run) && (tended === 'resting' || (silent && tended === 'unknown' && !waitsForPerson(run))));

/**
 * Whether no process carries a run that has work left, as after a restart of its machine.
 * @param {Standing} run
 * @param {Tended} tended
 * @returns {boolean}
 */
export const isLeftLying = (run, tended) => tended === 'resting' && isAtWork(run) && !isWithPeople(run);

/**
 * Where the run stands, in words. One the machine held up says that, whatever it was at, and so does
 * one that nothing works on, unless it did its part.
 * @param {Standing} run
 * @param {Tended} [tended]
 * @returns {Label}
 */
export function runLabel(run, tended = 'unknown') {
  if (isHeldUp(run)) {
    return HELD_UP;
  }
  return isLeftLying(run, tended) ? RESTS : LABELS[run.state];
}

/** How a run in this state stands when nothing else is known of it. @param {RunState} state @returns {Label} */
export const stateLabel = (state) => LABELS[state];

/** A state in words alone. @param {RunState} state @returns {string} */
export const stateWords = (state) => LABELS[state].words;

/**
 * What is worth knowing beside the state: the step of its pipeline the run stands on, the round, once
 * the work was sent back, and how the checks ended. While they run again, their last result is about
 * work that has changed since.
 * @param {Standing} run
 * @returns {readonly string[]}
 */
export const runFacts = ({ state, round, checks, place }) => [
  ...(place === null ? [] : [`${place.step}, ${tr('{here} of {count}', { here: place.number, count: place.of })}`]),
  ...(round > 1 ? [tr('Round {round}', { round })] : []),
  ...(checks === null || JUDGING.has(state) ? [] : [tr('{passed} of {count} checks passed', { passed: checks.passed, count: checks.total })]),
];
