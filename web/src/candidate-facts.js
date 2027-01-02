// @ts-check
/** What a report of a candidate holds besides its verdict, in words. */

import { namesOf } from './candidate-names.js';
import { tr, trCount, trList, trOf } from './translate.js';

/** @typedef {import('./candidate-report.js').CandidateReport} CandidateReport */
/** @typedef {import('./candidate-report.js').Outcome} Outcome */
/** @typedef {import('./candidate-report.js').Trial} Trial */
/** @typedef {import('./candidate-report.js').Printed} Printed */

/** The beginning of a list as one text, with how many follow. @param {import('./candidate-report.js').Some<string>} some */
export const listed = ({ first, more }) => trList(more === 0 ? first : [...first, trCount('{count} more', '{count} more', more)]);

/** @param {number} others */
const alsoFailed = (others) => (others === 0 ? '' : `, ${trCount('and 1 more check failed', 'and {count} more checks failed', others)}`);

/** @type {{ [K in Outcome['kind']]: (outcome: Extract<Outcome, { kind: K }>, report: CandidateReport) => string }} */
const ENDED = {
  passed: () => trOf('a trial', 'passed'),
  joined: () => tr('the changes joined'),
  failed: ({ step, how, others }) => `${tr('{check} failed, {how}', { check: step, how })}${alsoFailed(others)}`,
  not_started: ({ step, others }) => `${tr('{check} could not be started', { check: step })}${alsoFailed(others)}`,
  conflict: ({ change, files }, report) => {
    const name = namesOf(report, [change]);
    return files.first.length === 0 ? tr('{change} did not join', { change: name }) : tr('{change} did not join: {files}', { change: name, files: listed(files) });
  },
  no_answer: ({ why }) => tr('no answer: {why}', { why }),
};

/** @template {Outcome['kind']} K @param {K} kind @param {Extract<Outcome, { kind: K }>} outcome @param {CandidateReport} report */
const ended = (kind, outcome, report) => ENDED[kind](outcome, report);

/** How a trial ended. @param {Trial} trial @param {CandidateReport} report */
export const outcomeWords = ({ outcome }, report) => ended(outcome.kind, outcome, report);

/** What was tried. @param {Trial} trial @param {CandidateReport} report */
export function triedWords({ purpose, changes, inUsedTree }, report) {
  const isAll = changes.length === report.changes.length;
  const what = changes.length === 0 ? tr('the base alone') : isAll ? tr('all changes') : namesOf(report, changes);
  const again = purpose === 'whole_again' || purpose === 'found_again' ? tr('{changes} once more', { changes: what }) : what;
  return inUsedTree ? tr('{changes}, in a used tree', { changes: again }) : again;
}

/** What one of the ends of what was printed is called. @param {Printed} printed */
export const printedTitle = ({ step, trial, isCut }) => (isCut
  ? tr('The end of what {check} printed in trial {trial}', { check: step, trial })
  : tr('What {check} printed in trial {trial}', { check: step, trial }));

/** What became of a change that was left out. @param {CandidateReport['leftOut']['first'][number]} left @param {CandidateReport} report */
export function leftOutWords({ name, commits, stillIn, broughtBy }, report) {
  if (stillIn === 0) {
    return name;
  }
  const by = listed({ first: broughtBy.first.flatMap((place) => report.changes[place]?.name ?? []), more: broughtBy.more });
  return trCount('{name}: {still} of its {count} commit goes out all the same, with {changes}', '{name}: {still} of its {count} commits go out all the same, with {changes}', commits, { name, still: stillIn, changes: by });
}
