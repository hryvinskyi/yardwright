// @ts-check
/**
 * A managed run as the board shows it: where its machine last said it stands, parsed, and the words
 * for that. Why a run stopped is told to its holder alone, in the window of its item.
 */

import { count, flag, nullable, oneOf, record } from './shape.js';

/**
 * @typedef {'preparing' | 'implementing' | 'checking' | 'rechecking' | 'reviewing' | 'publishing'
 *   | 'waiting_for_ci' | 'waiting_for_answer' | 'waiting_for_person'
 *   | 'merged' | 'rejected' | 'failed' | 'stopped'} RunState
 */

/**
 * Where a run stands.
 * @typedef {object} Standing
 * @property {RunState} state
 * @property {boolean} heldUp whether something other than the work stopped it, until a person has it
 *   go on
 * @property {number} round how many times its agent was given the work, the first time included
 * @property {{ passed: number, total: number } | null} checks how the checks ended when they last ran
 */

/**
 * A state in words, drawn as a dot before them or as a tag around them.
 * @typedef {{ words: string, drawn: 'dot', tone: 'working' | 'review' }
 *   | { words: string, drawn: 'tag', tone: 'plain' | 'review' | 'warn' | 'bad' }} Label
 */

/** @type {Readonly<Record<RunState, Label>>} */
const LABELS = Object.freeze({
  preparing: { words: 'Preparing', drawn: 'dot', tone: 'working' },
  implementing: { words: 'Implementing', drawn: 'dot', tone: 'working' },
  checking: { words: 'Checks are running', drawn: 'dot', tone: 'working' },
  rechecking: { words: 'Checks run again', drawn: 'dot', tone: 'working' },
  waiting_for_ci: { words: 'Waits for CI', drawn: 'dot', tone: 'working' },
  reviewing: { words: 'Agent review', drawn: 'dot', tone: 'review' },
  publishing: { words: 'Opening the pull request', drawn: 'dot', tone: 'review' },
  waiting_for_answer: { words: 'Waits for an answer', drawn: 'tag', tone: 'warn' },
  waiting_for_person: { words: 'Pull request to review', drawn: 'tag', tone: 'review' },
  merged: { words: 'Merged', drawn: 'tag', tone: 'plain' },
  rejected: { words: 'Pull request closed', drawn: 'tag', tone: 'plain' },
  failed: { words: 'Run failed', drawn: 'tag', tone: 'bad' },
  stopped: { words: 'Run stopped', drawn: 'tag', tone: 'plain' },
});

/** @type {Label} */
const HELD_UP = Object.freeze({ words: 'Held up by the machine', drawn: 'tag', tone: 'warn' });

/** The states after which nothing more happens in a run. @type {ReadonlySet<RunState>} */
const OVER = new Set(/** @type {const} */ (['merged', 'rejected', 'failed', 'stopped']));

/** The states in which the project's checks are at work. @type {ReadonlySet<RunState>} */
const JUDGING = new Set(/** @type {const} */ (['checking', 'rechecking']));

/** The states in which the run waits for a person. @type {ReadonlySet<RunState>} */
const WAITING = new Set(/** @type {const} */ (['waiting_for_answer', 'waiting_for_person']));

/** The states in which an agent works on the run. @type {ReadonlySet<RunState>} */
const AGENTS_WORK = new Set(/** @type {const} */ (['implementing', 'reviewing']));

/** Every state a run can be in. @type {readonly RunState[]} */
export const RUN_STATES = /** @type {RunState[]} */ (Object.keys(LABELS));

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
  };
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
 * @returns {boolean}
 */
export const hasAgentAtWork = (run) => AGENTS_WORK.has(run.state) && !isHeldUp(run);

/** What the holder of a run the machine held up does, up to the command that has it go on. */
export const SETTLE_FIRST = 'Settle the cause, then have it go on there: ';

/**
 * The command that has a run go on, on the machine it works on.
 * @param {string} run its key
 * @returns {string}
 */
export const resumeCommand = (run) => `yw run resume ${run}`;

/**
 * Where the run stands, in words. One the machine held up says that, whatever it was at.
 * @param {Standing} run
 * @returns {Label}
 */
export const runLabel = (run) => (isHeldUp(run) ? HELD_UP : LABELS[run.state]);

/** A state in words alone. @param {RunState} state @returns {string} */
export const stateWords = (state) => LABELS[state].words;

/**
 * What is worth knowing beside the state: the round, once the work was sent back, and how the checks
 * ended. While they run again, their last result is about work that has changed since.
 * @param {Standing} run
 * @returns {readonly string[]}
 */
export const runFacts = ({ state, round, checks }) => [
  ...(round > 1 ? [`Round ${round}`] : []),
  ...(checks === null || JUDGING.has(state) ? [] : [`${checks.passed} of ${checks.total} checks passed`]),
];
