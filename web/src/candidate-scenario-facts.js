// @ts-check
/** What a way to make a candidate does, in words, for a person who chooses one. */

import { lengthText } from './amount-text.js';
import { listed } from './candidate-facts.js';
import { tr, trCount } from './translate.js';

/** @typedef {import('./candidate-scenarios.js').Scenario} Scenario */

const MINUTE_MS = 60_000;

/** @type {Readonly<Record<Scenario['base']['is'], (name: string, recipient: string) => string>>} */
const ONTO = Object.freeze({
  ref: (base, recipient) => tr('onto {base}, for {recipient}', { base, recipient }),
  tag: (pattern, recipient) => tr('onto the last version among {pattern}, for {recipient}', { pattern, recipient }),
});

/** What the changes are joined to and for whom, what checks them, and how much that takes at most. @param {Scenario} scenario */
export const scenarioFacts = ({ base, recipient, checks, trials, minutes }) => [
  ONTO[base.is](base.name, recipient),
  ...(checks.first.length === 0 ? [] : [listed(checks)]),
  trCount('up to 1 trial, {time}', 'up to {count} trials, {time}', trials, { time: lengthText(minutes * MINUTE_MS) ?? '' }),
].join(' · ');
