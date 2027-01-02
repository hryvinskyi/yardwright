// @ts-check
/**
 * The ways to make a candidate that the file of a checkout names, parsed: what its changes are joined to, by what
 * they are checked, whether a page may publish it, and what the machine lacks for it. Pure: nothing here asks or draws.
 */

import { shownText, some } from './candidate-report.js';
import { count, flag, oneOf, oneWay, record, text } from './shape.js';

/** @template T @typedef {import('./shape.js').Parse<T>} Parse */
/** @template T @typedef {import('./candidate-report.js').Some<T>} Some */

/** What the changes are joined to: a ref, or the last version among the tags of a pattern. @typedef {{ is: 'ref' | 'tag', name: string }} Base */

/** From where a candidate of it can be published: from nowhere, from a terminal only, or from a page too. @typedef {'none' | 'terminal' | 'browser'} Publication */

/**
 * @typedef {object} Scenario
 * @property {string} name as it is asked for
 * @property {Base} base
 * @property {string} recipient
 * @property {boolean} listsChanges whether a command of the project names the changes
 * @property {Some<string>} checks what they are called
 * @property {number} trials the most that are made
 * @property {number} minutes the most that they take together
 * @property {Publication} publication
 * @property {{ changes: Some<string>, checks: Some<string>, publication: Some<string> }} lacks the variables that the
 *   listener does not have, of the command that names the changes, of the checks and of the program that publishes
 */

/** What the file there says of the ways to make a candidate; `more` of them are not told. @typedef {{ is: 'told', first: readonly Scenario[], more: number } | { is: 'no_file' } | { is: 'unusable', why: string }} Scenarios */

const base = oneWay(/** @type {Readonly<Record<string, Parse<Base>>>} */ ({
  ref: (value, path) => ({ is: 'ref', name: shownText(value, path) }),
  tag: (value, path) => ({ is: 'tag', name: shownText(value, path) }),
}));

/** @type {readonly Publication[]} */
const PUBLICATIONS = ['none', 'terminal', 'browser'];

/** @type {Parse<Scenario>} */
const scenario = (value, path) => {
  const raw = record(value, path);
  const lacks = record(raw.lacks, `${path}.lacks`);
  return {
    name: text(raw.name, `${path}.name`),
    base: base(raw.base, `${path}.base`),
    recipient: shownText(raw.recipient, `${path}.recipient`),
    listsChanges: flag(raw.lists_changes, `${path}.lists_changes`),
    checks: some(shownText)(raw.checks, `${path}.checks`),
    trials: count(raw.trials, `${path}.trials`),
    minutes: count(raw.minutes, `${path}.minutes`),
    publication: oneOf(PUBLICATIONS)(raw.publication, `${path}.publication`),
    lacks: {
      changes: some(text)(lacks.changes, `${path}.lacks.changes`),
      checks: some(text)(lacks.checks, `${path}.lacks.checks`),
      publication: some(text)(lacks.publication, `${path}.lacks.publication`),
    },
  };
};

export const scenarios = oneWay(/** @type {Readonly<Record<string, Parse<Scenarios>>>} */ ({
  told: (value, path) => ({ is: 'told', ...some(scenario)(value, path) }),
  no_file: () => ({ is: 'no_file' }),
  unusable: (value, path) => ({ is: 'unusable', why: shownText(value, path) }),
}));
