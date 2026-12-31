// @ts-check
/**
 * What a branch changes and whom that reaches, in words: the sentence that sums it up, what a use rests
 * on, what a test showed, and why another item counts. What this page has no words for is said to be so:
 * it is neither left out nor taken for a proof.
 */

import { shortCommit } from './kanban-changes.js';
import { isProven, isWhole, sideOf } from './kanban-impact.js';
import { tr, trAnyOf, trCount, trList } from './translate.js';

/** @typedef {import('./kanban-impact.js').Compared} Compared */
/** @typedef {import('./kanban-impact.js').Ground} Ground */
/** @typedef {import('./kanban-impact.js').Spot} Spot */
/** @typedef {import('./kanban-impact.js').Use} Use */

/** Where a place is, as it is written. @param {Spot} spot @returns {string} */
export const spotText = ({ repository, path, line }) => `${repository === null ? '' : `${repository}:`}${path}${line === null ? '' : `:${line}`}`;

/** What an answer calls the code of a file that stands in no definition, such as an import. */
const NO_DEFINITION = '<file>';

/** Who uses something, and whether that is a name in the code. @param {import('./kanban-impact.js').Definition} definition */
export const userOf = ({ name }) => (name === NO_DEFINITION ? { words: tr('the file'), isName: false } : { words: name, isName: true });

/** How many of some uses are not proven. @param {number} amount */
export const unprovenText = (amount) => tr('{amount} unproven', { amount });

/** @param {Compared} told @returns {string} */
function usersOf(told) {
  const { uses, repositories } = told;
  if (uses.length === 0) {
    return isWhole(told)
      ? tr('nothing in {repositories} uses what changed', { repositories: trAnyOf(repositories) })
      : tr('it is not known whether anything uses what changed');
  }
  const far = uses.filter(({ distance }) => distance > 1).length;
  const unproven = uses.filter((use) => !isProven(use)).length;
  return [
    trCount('1 place uses what changed', '{count} places use what changed', uses.length),
    ...(far === 0 ? [] : [tr('{amount} through others', { amount: far })]),
    ...(unproven === 0 ? [] : [unprovenText(unproven)]),
  ].join(', ');
}

/** Where was looked, and in which state the uses are shown. @param {Compared} told @param {string} repository @returns {string} */
export function scopeOf(told, repository) {
  return [
    tr('Looked at {repositories}.', { repositories: trList(told.repositories) }),
    ...(sideOf(told) === 'before' ? [tr('Uses in {repository} are shown where they stood before the change.', { repository })] : []),
  ].join(' ');
}

/** What of the changes is no definition, such as a dependency. @param {number} rest @param {number} definitions */
const restOf = (rest, definitions) => (definitions === 0
  ? trCount('1 change', '{count} changes', rest)
  : trCount('1 other change', '{count} other changes', rest));

/** The sentence on top, which counts what is shown. @param {Compared} told @param {string} repository @returns {string} */
export function summaryOf(told, repository) {
  const { changes, base, stopped, goesOn } = told;
  if (changes.length === 0) {
    return isWhole(told)
      ? tr('No definition in {repository} is other than at {commit}.', { repository, commit: shortCommit(base) })
      : tr('It is not known whether anything in {repository} is other than at {commit}.', { repository, commit: shortCommit(base) });
  }
  const definitions = changes.filter(({ name }) => name !== null).length;
  const rest = changes.length - definitions;
  return [
    [
      ...(definitions === 0 ? [] : [trCount('1 definition changed', '{count} definitions changed', definitions)]),
      ...(rest === 0 ? [] : [restOf(rest, definitions)]),
    ].join(', '),
    usersOf(told),
    ...(goesOn ? [tr('there is more than is shown')] : []),
    ...(!goesOn && stopped !== null ? [tr('there may be more than is shown')] : []),
  ].join(' · ');
}

/** What each ground says, by the server's name for it. @type {Readonly<Record<string, (ground: Ground) => string>>} */
const GROUNDS = Object.freeze({
  declared: ({ steps }) => (steps.length === 0
    ? tr('the code states it')
    : steps.map(({ words, name }) => (name === null ? words : `${words} (${name})`))
      .reduce((before, after) => tr('{before}, then {after}', { before, after }))),
  build: ({ by }) => (by === null ? tr('bound by a build') : tr('bound by a build ({by})', { by })),
  adapter: ({ by }) => (by === null ? tr('answered by a program outside') : tr('answered by a program outside ({by})', { by })),
  manifest: ({ by }) => (by === null ? tr('named in a manifest') : tr('named in {by}', { by })),
  interface: ({ by }) => (by === null
    ? tr('the same operation in two documents')
    : tr('the same operation in two documents ({by})', { by })),
  coverage: ({ by }) => (by === null ? tr('seen when a test ran') : tr('seen when {by} ran', { by })),
  name: () => tr('only the name is the same'),
});

/** What a ground says; of one that this page does not know, only that. @param {Ground} ground @returns {string} */
const groundWords = (ground) => (Object.hasOwn(GROUNDS, ground.kind) ? GROUNDS[ground.kind]?.(ground) : undefined)
  ?? tr('evidence that this page has no words for');

/** What a use rests on, and what keeps it from being proven when it is not. @param {Use} use @returns {string} */
export function evidenceOf({ confidence, grounds }) {
  const said = grounds.length === 0 ? tr('no evidence is told') : grounds.map(groundWords).join('; ');
  if (confidence === 'proven') {
    return said;
  }
  if (confidence === 'observed') {
    return tr('seen when it ran, not proven: {said}', { said });
  }
  const guessed = grounds.flatMap(({ steps }) => steps).find(({ weak }) => weak !== null);
  return guessed === undefined
    ? tr('not settled by the code: {said}', { said })
    : tr('a type is only {weak} at {place}: {said}', { weak: guessed.weak ?? '', place: spotText(guessed.spot), said });
}

/** What a test has to do with what changed. @param {import('./kanban-impact.js').Test} test @returns {string} */
export function testWords({ seen, results }) {
  if (!seen) {
    return tr('calls lead to it, and nothing shows that it ran it');
  }
  return results.length === 0 ? tr('ran it') : tr('ran it: {results}', { results: results.join(', ') });
}

/** Why another item counts, by the server's name for it. @type {Readonly<Record<string, string>>} */
const SHARED = Object.freeze({
  declaration: tr('changes the same file'),
  consumer: tr('changes a file that uses what changed'),
  contract: tr('relies on the same contract, or changes it'),
});

/** @param {string} ground @returns {string} */
export const sharedWords = (ground) => (Object.hasOwn(SHARED, ground) ? SHARED[ground] : undefined)
  ?? tr('has to do with it in a way that this page has no words for');

/**
 * What a use says, by the server's name for its relation: of what changed itself, and of a way that leads there.
 * @type {Readonly<Record<string, { direct: string, along: (way: string) => string }>>}
 */
const RELATIONS = Object.freeze({
  defines: { direct: tr('defines it'), along: (way) => tr('defines {way}', { way }) },
  references: { direct: tr('references it'), along: (way) => tr('references {way}', { way }) },
  implements: { direct: tr('implements it'), along: (way) => tr('implements {way}', { way }) },
  calls: { direct: tr('calls it'), along: (way) => tr('calls {way}', { way }) },
  may_call: { direct: tr('may call it'), along: (way) => tr('may call {way}', { way }) },
  depends_on: { direct: tr('depends on it'), along: (way) => tr('depends on {way}', { way }) },
  tested_by: { direct: tr('is tested by it'), along: (way) => tr('is tested by {way}', { way }) },
});

/** What is said of a relation that this page does not know. */
const RELATED = Object.freeze({
  direct: tr('is related to it'),
  along: (/** @type {string} */ way) => tr('is related to {way}', { way }),
});

/**
 * How somebody comes to what changed: the use itself, then the definitions on the way to `changed`. For a
 * contract it is the other way round, because what changed fulfils it.
 * @param {import('./kanban-impact.js').Reached} reached
 * @param {string} changed
 * @returns {string}
 */
export function wayOf({ use, who, through }, changed) {
  const way = through.length === 0 ? null : [...through, changed].join(' → ');
  if (use.from !== who) {
    return way === null ? tr('it implements this') : tr('{way} implements this', { way });
  }
  const { direct, along } = (Object.hasOwn(RELATIONS, use.relation) ? RELATIONS[use.relation] : undefined) ?? RELATED;
  return way === null ? direct : along(way);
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
