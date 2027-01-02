// @ts-check
/**
 * What a checkout answers to what is asked of its candidates, parsed: what is there, what came of a check, or a
 * word on what it was told to do. Pure: nothing here asks or draws.
 */

import { candidateReport, shownText, some } from './candidate-report.js';
import { count, flag, instant, list, nullable, ofKind, oneOf, oneWay, record, text } from './shape.js';

/** @template T @typedef {import('./shape.js').Parse<T>} Parse */
/** @template T @typedef {import('./candidate-report.js').Kinds<T>} Kinds */
/** @template T @typedef {Readonly<Record<string, Parse<T>>>} Ways */

/** How a candidate stands with its machine. @typedef {'checking' | 'open' | 'passed' | 'no_answer' | 'unsteady' | 'base_fails' | 'broken'} Standing */

/**
 * A candidate that is kept there, or one whose record cannot be read.
 * @typedef {{ kind: 'read', candidate: string, name: string, recipient: string, beganAt: Date, standing: Standing, trials: number, mostTrials: number, mayBeProposed: boolean }
 *   | { kind: 'unreadable', candidate: string, why: string }} Kept
 */

/** @typedef {'check' | 'again' | 'propose' | 'publish' | 'tell' | 'remove'} ProcessKind */

/** Why something came to no good end, in a word for programs and in the machine's own words. @typedef {{ code: string, words: string }} Said */

/** @typedef {{ kind: 'runs' } | { kind: 'done' } | { kind: 'refused', said: Said } | { kind: 'unsure', said: Said | null }} ProcessState */

/**
 * Something that was begun from a page, under the key it was asked for with. `candidate` is `null` until it is known.
 * @typedef {{ key: string, kind: ProcessKind, candidate: string | null, beganAt: Date, state: ProcessState }} Process
 */

/** What the file there says of the ways to make a candidate. @typedef {{ is: 'told', names: readonly string[] } | { is: 'no_file' } | { is: 'unusable', why: string }} Scenarios */

/**
 * What a checkout has of candidates.
 * @typedef {object} Here
 * @property {string} place the folder of the records: the checkouts of a machine with the same one share all of this
 * @property {Scenarios} scenarios
 * @property {readonly Kept[]} kept the last begun first
 * @property {boolean} hasMore whether others are kept than these
 * @property {readonly Process[]} processes the last begun first
 * @property {boolean} isBusyInTerminal whether a command that nobody asked for on a page is at work on them
 */

/**
 * Why nothing was begun, or nothing is told.
 * @typedef {{ is: 'no_record' | 'no_scenario' | 'not_among_them' | 'runs' | 'too_late' | 'not_from_browser' } | { is: 'not_started' | 'unreadable', words: string }} Refusal
 */

/**
 * @typedef {{ kind: 'here', here: Here } | { kind: 'report', report: import('./candidate-report.js').CandidateReport }
 *   | { kind: 'began' | 'stops' | 'over' } | { kind: 'refused', why: Refusal }} CandidateAnswer
 */

/** @type {readonly Standing[]} */
const STANDINGS = ['checking', 'open', 'passed', 'no_answer', 'unsteady', 'base_fails', 'broken'];

/** @type {readonly ProcessKind[]} */
const KINDS = ['check', 'again', 'propose', 'publish', 'tell', 'remove'];

const kept = ofKind(/** @type {Kinds<Kept>} */ ({
  read: (raw, path) => ({
    kind: 'read',
    candidate: text(raw.candidate, `${path}.candidate`),
    name: shownText(raw.name, `${path}.name`),
    recipient: shownText(raw.recipient, `${path}.recipient`),
    beganAt: instant(raw.began_at, `${path}.began_at`),
    standing: oneOf(STANDINGS)(raw.standing, `${path}.standing`),
    trials: count(raw.trials, `${path}.trials`),
    mostTrials: count(raw.most_trials, `${path}.most_trials`),
    mayBeProposed: flag(raw.may_be_proposed, `${path}.may_be_proposed`),
  }),
  unreadable: (raw, path) => ({ kind: 'unreadable', candidate: text(raw.candidate, `${path}.candidate`), why: shownText(raw.why, `${path}.why`) }),
}));

/** @type {Parse<Said>} */
const said = (value, path) => {
  const raw = record(value, path);
  return { code: text(raw.code, `${path}.code`), words: shownText(raw.words, `${path}.words`) };
};

const state = ofKind(/** @type {Kinds<ProcessState>} */ ({
  runs: () => ({ kind: 'runs' }),
  done: () => ({ kind: 'done' }),
  refused: (raw, path) => ({ kind: 'refused', said: said(raw, path) }),
  unsure: (raw, path) => ({ kind: 'unsure', said: nullable(said)(raw.said, `${path}.said`) }),
}));

/** @type {Parse<Process>} */
const process = (value, path) => {
  const raw = record(value, path);
  return {
    key: text(raw.key, `${path}.key`),
    kind: oneOf(KINDS)(raw.kind, `${path}.kind`),
    candidate: nullable(text)(raw.candidate, `${path}.candidate`),
    beganAt: instant(raw.began_at, `${path}.began_at`),
    state: state(raw.state, `${path}.state`),
  };
};

const scenarios = oneWay(/** @type {Ways<Scenarios>} */ ({
  told: (value, path) => ({ is: 'told', names: some((one, at) => shownText(record(one, at).name, `${at}.name`))(value, path).first }),
  no_file: () => ({ is: 'no_file' }),
  unusable: (value, path) => ({ is: 'unusable', why: shownText(value, path) }),
}));

/** @type {Parse<Here>} */
const here = (value, path) => {
  const raw = record(value, path);
  return {
    place: text(raw.place, `${path}.place`),
    scenarios: scenarios(raw.scenarios, `${path}.scenarios`),
    kept: list(kept)(raw.kept, `${path}.kept`),
    hasMore: flag(raw.has_more, `${path}.has_more`),
    processes: list(process)(raw.processes, `${path}.processes`),
    isBusyInTerminal: flag(raw.is_busy_in_terminal, `${path}.is_busy_in_terminal`),
  };
};

const refusal = oneWay(/** @type {Ways<Refusal>} */ ({
  no_record: () => ({ is: 'no_record' }),
  no_scenario: () => ({ is: 'no_scenario' }),
  not_among_them: () => ({ is: 'not_among_them' }),
  runs: () => ({ is: 'runs' }),
  too_late: () => ({ is: 'too_late' }),
  not_from_browser: () => ({ is: 'not_from_browser' }),
  not_started: (value, path) => ({ is: 'not_started', words: shownText(value, path) }),
  unreadable: (value, path) => ({ is: 'unreadable', words: shownText(value, path) }),
}));

const told = oneWay(/** @type {Ways<CandidateAnswer>} */ ({
  here: (value, path) => ({ kind: 'here', here: here(value, path) }),
  report: (value, path) => ({ kind: 'report', report: candidateReport(value, path) }),
  began: () => ({ kind: 'began' }),
  stops: () => ({ kind: 'stops' }),
  over: () => ({ kind: 'over' }),
  refused: (value, path) => ({ kind: 'refused', why: refusal(value, path) }),
}));

/** @type {Parse<CandidateAnswer>} */
const answer = (value, path) => told(record(value, path).candidates, `${path}.candidates`);

/**
 * What a checkout answered; `null` while it did not.
 * @param {unknown} body the parsed JSON
 * @returns {CandidateAnswer | null}
 * @throws {import('./shape.js').ContractError} when the answer is not of that shape
 */
export const parseCandidateAnswer = (body) => nullable(answer)(record(body, '$').answer, '$.answer');
