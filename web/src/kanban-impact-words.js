// @ts-check
/**
 * What a branch changes and whom that reaches, in words: the sentence that sums it up, what a use rests
 * on, what a test showed, and why another item counts. What this page has no words for is said to be so:
 * it is neither left out nor taken for a proof.
 */

import { plural } from './amount-text.js';
import { shortCommit } from './kanban-changes.js';
import { isProven, isWhole, sideOf } from './kanban-impact.js';

/** @typedef {import('./kanban-impact.js').Compared} Compared */
/** @typedef {import('./kanban-impact.js').Ground} Ground */
/** @typedef {import('./kanban-impact.js').Spot} Spot */
/** @typedef {import('./kanban-impact.js').Use} Use */

/** Where a place is, as it is written. @param {Spot} spot @returns {string} */
export const spotText = ({ repository, path, line }) => `${repository === null ? '' : `${repository}:`}${path}${line === null ? '' : `:${line}`}`;

/** What an answer calls the code of a file that stands in no definition, such as an import. */
const NO_DEFINITION = '<file>';

/** Who uses something, and whether that is a name in the code. @param {import('./kanban-impact.js').Definition} definition */
export const userOf = ({ name }) => (name === NO_DEFINITION ? { words: 'the file', isName: false } : { words: name, isName: true });

/** Some names in a sentence, with `last` before the last of them. @param {readonly string[]} names @param {'and' | 'or'} last */
const listed = (names, last) => [names.slice(0, -1).join(', '), ...names.slice(-1)].filter((part) => part !== '').join(` ${last} `);

/** @param {Compared} told @returns {string} */
function usersOf(told) {
  const { uses, repositories } = told;
  if (uses.length === 0) {
    return isWhole(told) ? `nothing in ${listed(repositories, 'or')} uses what changed` : 'it is not known whether anything uses what changed';
  }
  const far = uses.filter(({ distance }) => distance > 1).length;
  const unproven = uses.filter((use) => !isProven(use)).length;
  return [
    `${plural(uses.length, 'place')} ${uses.length === 1 ? 'uses' : 'use'} what changed`,
    ...(far === 0 ? [] : [`${far} through others`]),
    ...(unproven === 0 ? [] : [`${unproven} unproven`]),
  ].join(', ');
}

/** Where was looked, and in which state the uses are shown. @param {Compared} told @param {string} repository @returns {string} */
export function scopeOf(told, repository) {
  const isBefore = sideOf(told) === 'before';
  return `Looked at ${listed(told.repositories, 'and')}.${isBefore ? ` Uses in ${repository} are shown where they stood before the change.` : ''}`;
}

/** What of the changes is no definition, such as a dependency. @param {number} rest @param {number} definitions */
const restOf = (rest, definitions) => plural(rest, definitions === 0 ? 'change' : 'other change');

/** The sentence on top, which counts what is shown. @param {Compared} told @param {string} repository @returns {string} */
export function summaryOf(told, repository) {
  const { changes, base, stopped, goesOn } = told;
  if (changes.length === 0) {
    return isWhole(told)
      ? `No definition in ${repository} is other than at ${shortCommit(base)}.`
      : `It is not known whether anything in ${repository} is other than at ${shortCommit(base)}.`;
  }
  const definitions = changes.filter(({ name }) => name !== null).length;
  const rest = changes.length - definitions;
  return [
    [
      ...(definitions === 0 ? [] : [`${plural(definitions, 'definition')} changed`]),
      ...(rest === 0 ? [] : [restOf(rest, definitions)]),
    ].join(', '),
    usersOf(told),
    ...(goesOn ? ['there is more than is shown'] : []),
    ...(!goesOn && stopped !== null ? ['there may be more than is shown'] : []),
  ].join(' · ');
}

/** What each ground says, by the server's name for it. @type {Readonly<Record<string, (ground: Ground) => string>>} */
const GROUNDS = Object.freeze({
  declared: ({ steps }) => (steps.length === 0
    ? 'the code states it'
    : steps.map(({ words, name }) => (name === null ? words : `${words} (${name})`)).join(', then ')),
  build: ({ by }) => `bound by a build${by === null ? '' : ` (${by})`}`,
  adapter: ({ by }) => `answered by a program outside${by === null ? '' : ` (${by})`}`,
  manifest: ({ by }) => `named in ${by ?? 'a manifest'}`,
  interface: ({ by }) => `the same operation in two documents${by === null ? '' : ` (${by})`}`,
  coverage: ({ by }) => `seen when ${by ?? 'a test'} ran`,
  name: () => 'only the name is the same',
});

/** What a ground says; of one that this page does not know, only that. @param {Ground} ground @returns {string} */
const groundWords = (ground) => (Object.hasOwn(GROUNDS, ground.kind) ? GROUNDS[ground.kind]?.(ground) : undefined)
  ?? 'evidence that this page has no words for';

/** What a use rests on, and what keeps it from being proven when it is not. @param {Use} use @returns {string} */
export function evidenceOf({ confidence, grounds }) {
  const said = grounds.length === 0 ? 'no evidence is told' : grounds.map(groundWords).join('; ');
  if (confidence === 'proven') {
    return said;
  }
  if (confidence === 'observed') {
    return `seen when it ran, not proven: ${said}`;
  }
  const guessed = grounds.flatMap(({ steps }) => steps).find(({ weak }) => weak !== null);
  return guessed === undefined
    ? `not settled by the code: ${said}`
    : `a type is only ${guessed.weak} at ${spotText(guessed.spot)}: ${said}`;
}

/** What a test has to do with what changed. @param {import('./kanban-impact.js').Test} test @returns {string} */
export function testWords({ seen, results }) {
  if (!seen) {
    return 'calls lead to it, and nothing shows that it ran it';
  }
  return results.length === 0 ? 'ran it' : `ran it: ${results.join(', ')}`;
}

/** Why another item counts, by the server's name for it. @type {Readonly<Record<string, string>>} */
const SHARED = Object.freeze({
  declaration: 'changes the same file',
  consumer: 'changes a file that uses what changed',
  contract: 'relies on the same contract, or changes it',
});

/** @param {string} ground @returns {string} */
export const sharedWords = (ground) => (Object.hasOwn(SHARED, ground) ? SHARED[ground] : undefined)
  ?? 'has to do with it in a way that this page has no words for';

/**
 * How somebody comes to what changed: the use itself, then the definitions on the way to `changed`. For a
 * contract it is the other way round, because what changed fulfils it.
 * @param {import('./kanban-impact.js').Reached} reached
 * @param {string} changed
 * @returns {string}
 */
export function wayOf({ use, who, through }, changed) {
  const way = through.length === 0 ? 'it' : [...through, changed].join(' → ');
  return use.from === who ? `${use.words} ${way}` : `${way} ${use.words} this`;
}

/**
 * Why another item counts, each reason once with the files it is about.
 * @param {import('./kanban-impact.js').Other['shared']} shared
 * @returns {string[]}
 */
export function reasonsOf(shared) {
  /** @type {Map<string, string[]>} */
  const reasons = new Map();
  for (const { ground, path } of shared) {
    const words = sharedWords(ground);
    reasons.set(words, [...(reasons.get(words) ?? []), path]);
  }
  return [...reasons].map(([words, paths]) => `${words}: ${paths.join(', ')}`);
}
