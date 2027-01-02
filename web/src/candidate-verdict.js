// @ts-check
/**
 * What came of checking a candidate, in sentences: what was found first, and then what of it is not proven.
 * That a check fails is known from its exit status alone, so nothing here says why it fails.
 */

import { namesOf } from './candidate-names.js';
import { tr, trCount, trList } from './translate.js';

/** @typedef {import('./candidate-report.js').CandidateReport} CandidateReport */
/** @typedef {import('./candidate-report.js').Verdict} Verdict */
/** @typedef {import('./candidate-report.js').Failure} Failure */
/** @typedef {import('./candidate-report.js').Stopped} Stopped */
/** @typedef {Extract<Verdict, { kind: 'broken' }>} Broken */

/** @typedef {{ tone: 'plain' | 'bad' | 'warn', first: string, more: readonly string[] }} Told */

/** What failed, for the sentences about it: a command, one that did not start, or the joining of a change. @typedef {{ is: 'failed' | 'unstarted' | 'conflict', name: string }} Failed */

/** @param {CandidateReport} report @param {Failure} failure @returns {Failed} */
const failedIn = (report, failure) => (failure.kind === 'conflict'
  ? { is: 'conflict', name: namesOf(report, [failure.change]) }
  : { is: failure.hasStarted ? 'failed' : 'unstarted', name: failure.step });

/** @type {Readonly<Record<Failed['is'], (name: string, changes: string) => string>>} */
const UNSTEADY = Object.freeze({
  failed: (check, changes) => tr('{check} failed with {changes}, and then it did not, on the same commits. So nothing that was checked can be trusted.', { check, changes }),
  unstarted: (check, changes) => tr('{check} could not be started with {changes}, and then it could, on the same commits. So nothing that was checked can be trusted.', { check, changes }),
  conflict: (change, changes) => tr('{change} did not join with {changes}, and then it did, on the same commits. So nothing that was checked can be trusted.', { change, changes }),
});

/** @type {Readonly<Record<Failed['is'], (name: string) => string>>} */
const BASE_FAILS = Object.freeze({
  failed: (check) => tr('{check} fails without any of the changes, so this says nothing of them.', { check }),
  unstarted: (check) => tr('{check} cannot be started without any of the changes, so this says nothing of them.', { check }),
  conflict: (change) => tr('{change} did not join the base, so this says nothing of the changes.', { change }),
});

/** @type {Readonly<Record<Stopped, string>>} */
const LOOKED_NO_FURTHER = Object.freeze({
  trials: tr('It was looked for no further: the trials were used up.'),
  time: tr('It was looked for no further: the time was up.'),
  no_answers: tr('It was looked for no further: trials in a row had no answer.'),
});

/** The changes that are not there only because another one needs them. @param {Broken} found */
const ownOf = ({ changes, needed }) => changes.filter((place) => !needed.includes(place));

/** Whether it is proven that all of the changes are needed for the failure. @param {Broken} found */
const isProven = ({ comesBack, unproven: { first, more } }) => comesBack && first.length === 0 && more === 0;

/** Who makes a command fail. @param {CandidateReport} report @param {Broken} found @param {Failed} failed */
function breaksCheck(report, { changes: places }, { is, name: check }) {
  const changes = namesOf(report, places);
  if (places.length === 1) {
    return is === 'failed' ? tr('{changes} breaks {check} by itself.', { changes, check }) : tr('{changes} makes it impossible to start {check}.', { changes, check });
  }
  return is === 'failed' ? tr('{changes} break {check} together.', { changes, check }) : tr('{changes} make it impossible to start {check}.', { changes, check });
}

/** Who does not join. @param {CandidateReport} report @param {Broken} found */
function joinsNot(report, found) {
  const places = ownOf(found);
  const own = namesOf(report, places);
  const needed = namesOf(report, found.needed);
  if (places.length === 1) {
    return found.needed.length === 0
      ? tr('{change} does not join the base.', { change: own })
      : tr('{change} does not join the base with {needed}, which it needs.', { change: own, needed });
  }
  return found.needed.length === 0
    ? tr('{changes} do not join each other.', { changes: own })
    : tr('{changes} do not join each other with {needed}, which one of them needs.', { changes: own, needed });
}

/** What was seen when one of the changes was left out. @param {CandidateReport} report @param {Broken} found @param {boolean} isConflict */
function leftOut(report, found, isConflict) {
  const own = ownOf(found);
  if (found.changes.length === 1 || (isConflict && own.length === 1)) {
    return null;
  }
  const changes = namesOf(report, own);
  if (found.needed.length > 0) {
    if (own.length === 1) {
      return tr('Without {changes} it passes.', { changes });
    }
    return isConflict ? tr('Without any one of {changes} the rest joins.', { changes }) : tr('Without any one of {changes} it passes.', { changes });
  }
  if (own.length === 2) {
    return isConflict ? tr('Without either one the rest joins.') : tr('Without either one it passes.');
  }
  return isConflict ? tr('Without any one of them the rest joins.') : tr('Without any one of them it passes.');
}

/** What of that is not proven. @param {CandidateReport} report @param {Broken} found @returns {readonly string[]} */
function doubts(report, { unproven, comesBack }) {
  return [
    ...unproven.first.map(({ without, trial }) => (trial === null
      ? tr('Without {changes}: not tried.', { changes: namesOf(report, without) })
      : tr('Without {changes}: trial {trial} does not tell.', { changes: namesOf(report, without), trial }))),
    ...(unproven.more === 0 ? [] : [trCount('1 more is not proven.', '{count} more are not proven.', unproven.more)]),
    ...(comesBack ? [] : [tr('The failure was not seen once more on just these changes.')]),
  ];
}

/** @param {CandidateReport} report @param {Broken} found @returns {Told} */
function brokenIs(report, found) {
  const failed = failedIn(report, found.failure);
  const isConflict = failed.is === 'conflict';
  const who = isConflict ? joinsNot(report, found) : breaksCheck(report, found, failed);
  const proven = isProven(found);
  const seen = proven ? leftOut(report, found, isConflict) : found.changes.length === 1 ? null : tr('Whether it takes all of them is not known.');
  const { alsoFailed, needed, stopped } = found;
  const others = [...alsoFailed.first, ...(alsoFailed.more === 0 ? [] : [trCount('{count} more', '{count} more', alsoFailed.more)])];
  return {
    tone: 'bad',
    first: seen === null ? who : `${who} ${seen}`,
    more: [
      ...(proven ? [tr('Other changes may cause the same failure too.')] : doubts(report, found)),
      ...(stopped === null ? [] : [LOOKED_NO_FURTHER[stopped]]),
      ...(isConflict || needed.length === 0 ? [] : [tr('Another of them cannot be joined without {changes}, so it was not tried so.', { changes: namesOf(report, needed) })]),
      ...(others.length === 0 ? [] : [tr('Failed too, and its cause was not looked for: {checks}.', { checks: trList(others) })]),
      ...(isConflict ? [] : [tr('Which check fails was compared, and not why.')]),
    ],
  };
}

/** @type {{ [K in Verdict['kind']]: (report: CandidateReport, verdict: Extract<Verdict, { kind: K }>) => Told }} */
const TOLD = {
  passed: () => ({ tone: 'plain', first: tr('The changes join, and every check passes on the result.'), more: [] }),
  no_answer: (_, { why }) => ({ tone: 'warn', first: tr('There is no answer. This says nothing against the changes.'), more: [why] }),
  unsteady: (report, { failure, changes }) => {
    const { is, name } = failedIn(report, failure);
    return { tone: 'warn', first: UNSTEADY[is](name, namesOf(report, changes)), more: [] };
  },
  base_fails: (report, { failure }) => {
    const { is, name } = failedIn(report, failure);
    return { tone: 'warn', first: BASE_FAILS[is](name), more: [] };
  },
  broken: brokenIs,
};

/** @template {Verdict['kind']} K @param {CandidateReport} report @param {Extract<Verdict, { kind: K }>} verdict @param {K} kind */
const told = (report, verdict, kind) => TOLD[kind](report, verdict);

/**
 * What came of the check that a report tells of.
 * @param {CandidateReport} report
 * @param {import('./candidate-rows.js').Row['standing']} standing how the candidate stands now
 * @returns {Told}
 */
export function verdictOf(report, standing) {
  const { verdict } = report;
  if (verdict === null) {
    return { tone: 'plain', first: standing === 'checking' ? tr('The check goes on, and nothing is found yet.') : tr('The check did not come to its end, so nothing is known yet.'), more: [] };
  }
  return told(report, verdict, verdict.kind);
}
