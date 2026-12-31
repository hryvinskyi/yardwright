// @ts-check
/**
 * The pool of worktrees of a machine, as the machine tells it to whoever has its code: what its file says,
 * what holds where that says nothing, and how many of the worktrees are ready. Parsed from what was opened.
 * Pure.
 */

import { count, flag, list, nullable, oneOf, oneWay, record, text } from './shape.js';

/** A field that is a text, by its key in the file. @typedef {'prepare' | 'reset' | 'idle' | 'idle_after' | 'root' | 'prefix' | 'base'} TextField */

/** @typedef {'count' | TextField} Field */

/** What the texts say: empty for a key that is not there, `null` for one that only the file shows and changes. @typedef {Readonly<Record<TextField, string | null>>} Texts */

/** What holds where the file says nothing; `root` is `null` where the checkout has no name to put a folder beside. @typedef {{ root: string | null, prefix: string, base: string, idle_after: string }} Defaults */

/** How many worktrees are ready, and whether the others are being prepared. @typedef {{ ready: number, isPreparing: boolean }} Worktrees */

/**
 * The pool as it stands, with what tells whether it is still this one, and the changes the machine made
 * last, by the key that the page gave to each. `fields` and `worktrees` are `null` where there is no pool,
 * and `leftIn` is the folder in which the last change left the worktrees there were before it.
 * @typedef {{
 *   fields: (Texts & { readonly count: number }) | null,
 *   defaults: Defaults,
 *   digest: string,
 *   made: readonly string[],
 *   worktrees: Worktrees | null,
 *   leftIn: string | null,
 * }} Standing
 */

/** The rule that a field breaks. @typedef {(typeof FAULTS)[number]} Fault */

/** A worktree that a change would take from who holds it, and the field that takes it. @typedef {{ name: string, field: 'root' | 'prefix' | 'count', holder: string }} Held */

/** A run in the way of a pool, as it works in a tree of its own. @typedef {{ run: string, why: 'own_tree' }} RunInTheWay */

/**
 * Why the machine changed nothing: the pool is another by now; a field cannot be so; somebody holds
 * worktrees that would go; runs are in the way; the file is a link; or it could not be written.
 * @typedef {{ is: 'changed', standing: Standing }
 *   | { is: 'field', field: Field, why: Fault }
 *   | { is: 'held', worktrees: readonly Held[] }
 *   | { is: 'runs_at_work', runs: readonly RunInTheWay[] }
 *   | { is: 'linked' | 'not_written' }} Refusal
 */

/** Why the machine has nothing to show: a file it cannot use, or it did not know what was asked. @typedef {'unusable' | 'not_understood'} NotShown */

/** @typedef {{ kind: 'stands', standing: Standing } | { kind: 'closed', why: NotShown } | { kind: 'refused', refusal: Refusal }} PoolAnswer */

/** @type {readonly TextField[]} */
export const TEXT_FIELDS = Object.freeze(/** @type {const} */ (['prepare', 'reset', 'idle', 'idle_after', 'root', 'prefix', 'base']));

/** @type {readonly Field[]} */
export const FIELDS = Object.freeze(/** @type {const} */ (['count', ...TEXT_FIELDS]));

const FAULTS = Object.freeze(/** @type {const} */ ([
  'empty', 'long', 'character', 'range', 'no_names', 'no_duration', 'no_ref', 'inside_checkout', 'around_checkout', 'no_parent', 'not_writable', 'in_file',
]));

/** What `each` answers for every text. @template T @param {(field: TextField) => T} each @returns {Record<TextField, T>} */
export const ofTexts = (each) => ({
  prepare: each('prepare'),
  reset: each('reset'),
  idle: each('idle'),
  idle_after: each('idle_after'),
  root: each('root'),
  prefix: each('prefix'),
  base: each('base'),
});

/**
 * What `parse` answers, or `null` where the value is `null`. One that is not there at all is refused: a form
 * that took it for a key the file lacks would take that key out of the file.
 * @template T
 * @param {import('./shape.js').Parse<T>} parse
 * @returns {import('./shape.js').Parse<T | null>}
 */
const orNull = (parse) => (value, path) => (value === null ? null : parse(value, path));

/** @type {import('./shape.js').Parse<string | null>} */
const shown = oneWay(/** @type {Record<string, (rest: unknown, path: string) => string | null>} */ ({ is: text, in_file: () => null }));

/** A key that may be missing. @type {import('./shape.js').Parse<string | null>} */
const shownIfThere = (value, path) => (value === null ? '' : shown(value, path));

/** @type {import('./shape.js').Parse<Standing['fields']>} */
const says = oneWay(/** @type {Record<string, (rest: unknown, path: string) => Standing['fields']>} */ ({
  none: () => null,
  fields: (rest, path) => {
    const raw = record(rest, path);
    return {
      count: count(raw.count, `${path}.count`),
      ...ofTexts((field) => (field === 'prepare' || field === 'reset' ? shown : shownIfThere)(raw[field], `${path}.${field}`)),
    };
  },
}));

/** @type {import('./shape.js').Parse<Defaults>} */
const defaults = (value, path) => {
  const raw = record(value, path);
  return {
    root: orNull(text)(raw.root, `${path}.root`),
    prefix: text(raw.prefix, `${path}.prefix`),
    base: text(raw.base, `${path}.base`),
    idle_after: text(raw.idle_after, `${path}.idle_after`),
  };
};

/** @type {import('./shape.js').Parse<Worktrees>} */
const worktrees = (value, path) => {
  const raw = record(value, path);
  return { ready: count(raw.ready, `${path}.ready`), isPreparing: flag(raw.preparing, `${path}.preparing`) };
};

/** @type {import('./shape.js').Parse<Standing>} */
const standing = (value, path) => {
  const raw = record(value, path);
  return {
    fields: says(raw.says, `${path}.says`),
    defaults: defaults(raw.defaults, `${path}.defaults`),
    digest: text(raw.digest, `${path}.digest`),
    made: list(text)(raw.made, `${path}.made`),
    worktrees: orNull(worktrees)(raw.worktrees, `${path}.worktrees`),
    leftIn: nullable(text)(raw.left_in, `${path}.left_in`),
  };
};

/** @type {import('./shape.js').Parse<Held>} */
const held = (value, path) => {
  const raw = record(value, path);
  return {
    name: text(raw.name, `${path}.name`),
    field: oneOf(/** @type {const} */ (['root', 'prefix', 'count']))(raw.field, `${path}.field`),
    holder: text(raw.holder, `${path}.holder`),
  };
};

/** @type {import('./shape.js').Parse<RunInTheWay>} */
const inTheWay = (value, path) => {
  const raw = record(value, path);
  return { run: text(raw.run, `${path}.run`), why: oneOf(/** @type {const} */ (['own_tree']))(raw.why, `${path}.why`) };
};

/** @type {import('./shape.js').Parse<Refusal>} */
const refusal = oneWay(/** @type {Record<string, (rest: unknown, path: string) => Refusal>} */ ({
  changed: (rest, path) => ({ is: 'changed', standing: standing(rest, path) }),
  field: (rest, path) => {
    const raw = record(rest, path);
    return { is: 'field', field: oneOf(FIELDS)(raw.field, `${path}.field`), why: oneOf(FAULTS)(raw.why, `${path}.why`) };
  },
  held: (rest, path) => ({ is: 'held', worktrees: list(held)(record(rest, path).worktrees, `${path}.worktrees`) }),
  runs_at_work: (rest, path) => ({ is: 'runs_at_work', runs: list(inTheWay)(record(rest, path).runs, `${path}.runs`) }),
  linked: () => ({ is: 'linked' }),
  not_written: () => ({ is: 'not_written' }),
}));

/** @type {import('./shape.js').Parse<PoolAnswer>} */
const aboutPool = oneWay(/** @type {Record<string, (rest: unknown, path: string) => PoolAnswer>} */ ({
  stands: (rest, path) => ({ kind: 'stands', standing: standing(rest, path) }),
  closed: (rest, path) => ({ kind: 'closed', why: oneOf(/** @type {const} */ (['unusable']))(rest, path) }),
  refused: (rest, path) => ({ kind: 'refused', refusal: refusal(rest, path) }),
}));

/** @type {import('./shape.js').Parse<PoolAnswer>} */
const answer = oneWay(/** @type {Record<string, (rest: unknown, path: string) => PoolAnswer>} */ ({
  pool: aboutPool,
  not_understood: () => ({ kind: 'closed', why: 'not_understood' }),
}));

/**
 * What the machine answered under its seal.
 * @param {unknown} opened the parsed JSON
 * @returns {PoolAnswer}
 * @throws {import('./shape.js').ContractError} when the answer is not of that shape
 */
export const parsePoolAnswer = (opened) => answer(opened, '$');
