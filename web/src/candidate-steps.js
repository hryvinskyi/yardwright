// @ts-check
/** What a person can do about a candidate of their machine, and which of it its state calls for. */

import { namesOf } from './candidate-names.js';
import { tr, trOf } from './translate.js';

/** @typedef {import('./candidate-rows.js').Row} Row */
/** @typedef {import('./candidate-rows.js').Want} Want */
/** @typedef {import('./candidate-report.js').CandidateReport} CandidateReport */

/** One step; what it does to others, or for good, is asked about first. @typedef {{ id: string, words: string, want: Want, asks: 'tell' | 'remove' | null }} Step */

/** @typedef {{ primary: Step | null, others: readonly Step[] }} Steps */

/** @type {Step} */
const PROPOSE = { id: 'propose', words: tr('Propose it'), want: { do: 'propose' }, asks: null };
/** @type {Step} */
const GO_ON = { id: 'go_on', words: tr('Go on'), want: { do: 'again', how: 'go_on' }, asks: null };
/** @type {Step} */
const ALL_OVER = { id: 'all_over', words: tr('Check again'), want: { do: 'again', how: 'all_over' }, asks: null };
/** @type {Step} */
const TELL = { id: 'tell', words: tr('Tell the items'), want: { do: 'tell' }, asks: 'tell' };
/** @type {Step} */
const REMOVE = { id: 'remove', words: trOf('a candidate', 'Remove…'), want: { do: 'remove' }, asks: 'remove' };

/** @param {CandidateReport | null} report @returns {readonly Step[]} */
const withoutSome = (report) => (report?.verdict?.kind === 'broken'
  ? report.verdict.without.first.map((places) => ({
    id: `without ${places.join(' ')}`,
    words: tr('Check without {changes}', { changes: namesOf(report, places) }),
    want: { do: 'again', how: { without: places } },
    asks: null,
  }))
  : []);

/**
 * The step that each standing calls for.
 * @type {Readonly<Record<Row['standing'], (row: Row, report: CandidateReport | null) => Step | null>>}
 */
const CALLS_FOR = Object.freeze({
  nameless: () => null,
  unreadable: () => null,
  checking: () => null,
  passed: ({ mayBeProposed }) => (mayBeProposed ? PROPOSE : null),
  open: () => GO_ON,
  no_answer: () => GO_ON,
  unsteady: () => ALL_OVER,
  base_fails: () => ALL_OVER,
  broken: (_, report) => withoutSome(report)[0] ?? (report?.mayGoOn === true ? GO_ON : ALL_OVER),
});

/** What can be done while a command of the terminal has the records. @param {Step} step */
const needsNoRecords = ({ want }) => want.do === 'propose' || want.do === 'tell';

/**
 * What can be done in a row now.
 * @param {Row} row
 * @param {CandidateReport | null} report `null` while it is not known
 * @returns {Steps}
 */
export function stepsOf(row, report) {
  const { check, standing, isAtWork, isProposed, hasFreeRecords } = row;
  if (check !== null) {
    return { primary: { id: 'stop', words: tr('Stop the check'), want: { do: 'stop', key: check }, asks: null }, others: [] };
  }
  if (isAtWork || isProposed || standing === 'nameless') {
    return { primary: null, others: [] };
  }
  const calledFor = CALLS_FOR[standing](row, report);
  const readable = standing === 'unreadable' ? [] : [
    ...withoutSome(report),
    ...(report?.mayGoOn === true && standing !== 'passed' ? [GO_ON] : []),
    ALL_OVER,
    ...(report?.hasItems === true ? [TELL] : []),
  ];
  const can = (/** @type {Step} */ step) => hasFreeRecords || needsNoRecords(step);
  return {
    primary: calledFor !== null && can(calledFor) ? calledFor : null,
    others: [...readable, REMOVE].filter((step) => step.id !== calledFor?.id && can(step)),
  };
}
