// @ts-check
/**
 * What came of checking a candidate, as its machine tells it, parsed. A change is named by its place among those
 * of the report, from 0. What others wrote is shown with every sign of it in sight, as it may not read as it runs.
 * Pure: nothing here asks or draws.
 */

import { withSignsShown } from './hidden-signs.js';
import { ContractError, count, flag, instant, list, nullable, ofKind, oneOf, record, text } from './shape.js';

/** @template T @typedef {import('./shape.js').Parse<T>} Parse */
/** @template T @typedef {Readonly<Record<string, (raw: Record<string, unknown>, path: string) => T>>} Kinds */

/** The beginning of a list, and how many follow. @template T @typedef {{ first: readonly T[], more: number }} Some */

/** @typedef {{ name: string, revision: string, title: string, item: string | null }} Change */

/**
 * What failed: a command, which may not even have started, or joining a change.
 * @typedef {{ kind: 'step', step: string, hasStarted: boolean } | { kind: 'conflict', change: number }} Failure
 */

/**
 * How a trial ended; `others` is how many more commands failed.
 * @typedef {{ kind: 'passed' } | { kind: 'joined' } | { kind: 'failed', step: string, how: string, others: number }
 *   | { kind: 'not_started', step: string, others: number } | { kind: 'conflict', change: number, files: Some<string> }
 *   | { kind: 'no_answer', why: string }} Outcome
 */

/** @typedef {'whole' | 'whole_again' | 'base' | 'narrowing' | 'found_again'} Purpose */

/** @typedef {{ number: number, purpose: Purpose, changes: readonly number[], inUsedTree: boolean, seconds: number, outcome: Outcome }} Trial */

/** Why nothing more was looked for. @typedef {'trials' | 'time' | 'no_answers'} Stopped */

/**
 * The changes that break a check.
 * @typedef {object} BrokenBy
 * @property {Failure} failure
 * @property {Some<string>} alsoFailed
 * @property {readonly number[]} changes
 * @property {readonly number[]} needed those of them that are there only because another one needs them
 * @property {boolean} comesBack whether the failure was seen once more on just these changes
 * @property {Some<{ without: readonly number[], trial: number | null }>} unproven those nobody knows to be needed for the failure, each with the trial that did not tell
 * @property {Some<readonly number[]>} without what can be left out to check the rest
 * @property {Stopped | null} stopped
 */

/**
 * @typedef {{ kind: 'passed' } | { kind: 'no_answer', why: string } | { kind: 'unsteady', failure: Failure, changes: readonly number[] }
 *   | { kind: 'base_fails', failure: Failure } | ({ kind: 'broken' } & BrokenBy)} Verdict
 */

/** The end of what a command printed; `file` is where all of it is, on the machine. @typedef {{ trial: number, step: string, how: string, tail: string, isCut: boolean, file: string }} Printed */

/** A change that was left out; `stillIn` of its commits go out all the same, with the changes at `broughtBy`. @typedef {{ name: string, commits: number, stillIn: number, broughtBy: Some<number> }} LeftOut */

/**
 * @typedef {object} CandidateReport
 * @property {string} candidate
 * @property {string} name
 * @property {string} recipient
 * @property {{ name: string, commit: string }} base
 * @property {string | null} commit the one that holds all changes, once they join
 * @property {readonly Change[]} changes in the order they are joined
 * @property {Some<{ change: number, needs: number, knownFrom: string }>} needs
 * @property {'no_items' | 'all' | 'some'} blockers of how many changes it is known what their items wait for
 * @property {Some<string>} inBase
 * @property {Some<LeftOut>} leftOut
 * @property {Some<string>} checkedBy
 * @property {{ name: string, system: string, git: string }} machine
 * @property {Date | null} triedAt
 * @property {readonly Trial[]} trials
 * @property {number} earlierTrials how many came before those
 * @property {Verdict | null} verdict
 * @property {readonly Printed[]} printed
 * @property {readonly string[]} reproduce the commands that show the failure by hand
 * @property {boolean} mayGoOn whether something was not tried yet
 * @property {boolean} hasItems whether a change that breaks it names its work item
 */

/** What others wrote, with every sign of it in sight. @type {Parse<string>} */
export const shownText = (value, path) => withSignsShown(text(value, path));

/** @template T @param {Parse<T>} each @returns {Parse<Some<T>>} */
export const some = (each) => (value, path) => {
  const raw = record(value, path);
  return { first: list(each)(raw.first, `${path}.first`), more: count(raw.more, `${path}.more`) };
};

/** @type {Parse<Change>} */
const change = (value, path) => {
  const raw = record(value, path);
  return {
    name: shownText(raw.name, `${path}.name`),
    revision: text(raw.revision, `${path}.revision`),
    title: shownText(raw.title, `${path}.title`),
    item: nullable(shownText)(raw.item, `${path}.item`),
  };
};

/** The place of one of `total` changes. @param {number} total @returns {Parse<number>} */
const placeAmong = (total) => (value, path) => {
  const place = count(value, path);
  if (place >= total) {
    throw new ContractError(path, 'the place of a change of this report');
  }
  return place;
};

/** @param {Parse<number>} place */
const failureOf = (place) => ofKind(/** @type {Kinds<Failure>} */ ({
  step: (raw, path) => ({ kind: 'step', step: shownText(raw.step, `${path}.step`), hasStarted: flag(raw.has_started, `${path}.has_started`) }),
  conflict: (raw, path) => ({ kind: 'conflict', change: place(raw.change, `${path}.change`) }),
}));

/** @param {Parse<number>} place */
const outcomeOf = (place) => ofKind(/** @type {Kinds<Outcome>} */ ({
  passed: () => ({ kind: 'passed' }),
  joined: () => ({ kind: 'joined' }),
  failed: (raw, path) => ({ kind: 'failed', step: shownText(raw.step, `${path}.step`), how: shownText(raw.how, `${path}.how`), others: count(raw.others, `${path}.others`) }),
  not_started: (raw, path) => ({ kind: 'not_started', step: shownText(raw.step, `${path}.step`), others: count(raw.others, `${path}.others`) }),
  conflict: (raw, path) => ({ kind: 'conflict', change: place(raw.change, `${path}.change`), files: some(shownText)(raw.files, `${path}.files`) }),
  no_answer: (raw, path) => ({ kind: 'no_answer', why: shownText(raw.why, `${path}.why`) }),
}));

/** @type {readonly Purpose[]} */
const PURPOSES = ['whole', 'whole_again', 'base', 'narrowing', 'found_again'];

/** @type {readonly Stopped[]} */
const STOPPED = ['trials', 'time', 'no_answers'];

/** @type {readonly CandidateReport['blockers'][]} */
const BLOCKERS = ['no_items', 'all', 'some'];

/** @param {Parse<number>} place @returns {Parse<Trial>} */
const trialOf = (place) => (value, path) => {
  const raw = record(value, path);
  return {
    number: count(raw.number, `${path}.number`),
    purpose: oneOf(PURPOSES)(raw.purpose, `${path}.purpose`),
    changes: list(place)(raw.changes, `${path}.changes`),
    inUsedTree: flag(raw.in_used_tree, `${path}.in_used_tree`),
    seconds: count(raw.seconds, `${path}.seconds`),
    outcome: outcomeOf(place)(raw.outcome, `${path}.outcome`),
  };
};

/** @param {Parse<number>} place */
const verdictOf = (place) => ofKind(/** @type {Kinds<Verdict>} */ ({
  passed: () => ({ kind: 'passed' }),
  no_answer: (raw, path) => ({ kind: 'no_answer', why: shownText(raw.why, `${path}.why`) }),
  unsteady: (raw, path) => ({ kind: 'unsteady', failure: failureOf(place)(raw.failure, `${path}.failure`), changes: list(place)(raw.changes, `${path}.changes`) }),
  base_fails: (raw, path) => ({ kind: 'base_fails', failure: failureOf(place)(raw.failure, `${path}.failure`) }),
  broken: (raw, path) => ({
    kind: 'broken',
    failure: failureOf(place)(raw.failure, `${path}.failure`),
    alsoFailed: some(shownText)(raw.also_failed, `${path}.also_failed`),
    changes: list(place)(raw.changes, `${path}.changes`),
    needed: list(place)(raw.needed, `${path}.needed`),
    comesBack: flag(raw.comes_back, `${path}.comes_back`),
    unproven: some((value, at) => {
      const one = record(value, at);
      return { without: list(place)(one.without, `${at}.without`), trial: nullable(count)(one.trial, `${at}.trial`) };
    })(raw.unproven, `${path}.unproven`),
    without: some(list(place))(raw.without, `${path}.without`),
    stopped: nullable(oneOf(STOPPED))(raw.stopped, `${path}.stopped`),
  }),
}));

/** @type {Parse<Printed>} */
const printed = (value, path) => {
  const raw = record(value, path);
  return {
    trial: count(raw.trial, `${path}.trial`),
    step: shownText(raw.step, `${path}.step`),
    how: shownText(raw.how, `${path}.how`),
    tail: shownText(raw.tail, `${path}.tail`),
    isCut: flag(raw.is_cut, `${path}.is_cut`),
    file: text(raw.file, `${path}.file`),
  };
};

/** @param {Parse<number>} place @returns {Parse<LeftOut>} */
const leftOutOf = (place) => (value, path) => {
  const raw = record(value, path);
  return {
    name: shownText(raw.name, `${path}.name`),
    commits: count(raw.commits, `${path}.commits`),
    stillIn: count(raw.still_in, `${path}.still_in`),
    broughtBy: some(place)(raw.brought_by, `${path}.brought_by`),
  };
};

/** @type {Parse<CandidateReport['machine']>} */
const machine = (value, path) => {
  const raw = record(value, path);
  return { name: shownText(raw.name, `${path}.name`), system: shownText(raw.system, `${path}.system`), git: shownText(raw.git, `${path}.git`) };
};

/** @type {Parse<CandidateReport>} */
export const candidateReport = (value, path) => {
  const raw = record(value, path);
  const changes = list(change)(raw.changes, `${path}.changes`);
  const place = placeAmong(changes.length);
  const base = record(raw.base, `${path}.base`);
  return {
    candidate: text(raw.candidate, `${path}.candidate`),
    name: shownText(raw.name, `${path}.name`),
    recipient: shownText(raw.recipient, `${path}.recipient`),
    base: { name: shownText(base.name, `${path}.base.name`), commit: text(base.commit, `${path}.base.commit`) },
    commit: nullable(text)(raw.commit, `${path}.commit`),
    changes,
    needs: some((one, at) => {
      const need = record(one, at);
      return { change: place(need.change, `${at}.change`), needs: place(need.needs, `${at}.needs`), knownFrom: shownText(need.known_from, `${at}.known_from`) };
    })(raw.needs, `${path}.needs`),
    blockers: oneOf(BLOCKERS)(raw.blockers, `${path}.blockers`),
    inBase: some(shownText)(raw.in_base, `${path}.in_base`),
    leftOut: some(leftOutOf(place))(raw.left_out, `${path}.left_out`),
    checkedBy: some(shownText)(raw.checked_by, `${path}.checked_by`),
    machine: machine(raw.machine, `${path}.machine`),
    triedAt: nullable(instant)(raw.tried_at, `${path}.tried_at`),
    trials: list(trialOf(place))(raw.trials, `${path}.trials`),
    earlierTrials: count(raw.earlier_trials, `${path}.earlier_trials`),
    verdict: nullable(verdictOf(place))(raw.verdict, `${path}.verdict`),
    printed: list(printed)(raw.printed, `${path}.printed`),
    reproduce: list(shownText)(raw.reproduce, `${path}.reproduce`),
    mayGoOn: flag(raw.may_go_on, `${path}.may_go_on`),
    hasItems: flag(raw.has_items, `${path}.has_items`),
  };
};
