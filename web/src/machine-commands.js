// @ts-check
/**
 * What the runs of a machine execute, as the machine tells it to whoever has its code: the commands around
 * the work, what an agent may run, the variables they all get, and the files that every tree is given.
 * Parsed from what was opened. Pure.
 */

import { count, list, nullable, oneOf, oneWay, record, text } from './shape.js';

/** A part of the commands, by its key in the file. @typedef {'prepare' | 'checks' | 'before_push' | 'clean_up' | 'commands' | 'variables' | 'copy'} Part */

/** A row of a part: what a person calls it, `null` in a part whose rows are one text each, and that text. @typedef {{ name: string | null, text: string }} Words */

/** What each part says; `null` for one that only the file shows and changes. @typedef {Readonly<Record<Part, readonly Words[] | null>>} Parts */

/**
 * The commands as they stand, with what tells whether they are still these, and the changes the machine made
 * last, by the key that the page gave to each.
 * @typedef {{ parts: Parts, digest: string, made: readonly string[] }} Standing
 */

/** The rule that something breaks; those that begin with `path_` are of a path to copy. @typedef {(typeof FAULTS)[number] | `path_${(typeof PATH_FAULTS)[number]}`} Fault */

/** Where among the commands something is: in a row, from 0, or in the part as a whole. @typedef {{ part: Part, row: number | null, field: 'name' | 'command' | 'was' | null }} Place */

/**
 * Why a run would not end as it should after a change: it compares the commands with those it began with,
 * or a yw leads it that cannot read the file any more.
 * @typedef {'compares' | 'led_by_an_older_yw'} WhyInTheWay
 */

/** @typedef {{ run: string, why: WhyInTheWay }} RunInTheWay */

/**
 * Why the machine changed nothing: the commands are others by now; something cannot be so; runs are in the
 * way; the file is a link; or it could not be written.
 * @typedef {{ is: 'changed', standing: Standing }
 *   | { is: 'field', place: Place, why: Fault }
 *   | { is: 'runs_at_work', runs: readonly RunInTheWay[] }
 *   | { is: 'linked' | 'not_written' }} Refusal
 */

/** Why the machine has nothing to show: no settings of runs, or some it cannot use; or it did not know what was asked. @typedef {'no_file' | 'unusable' | 'not_understood'} NotShown */

/** @typedef {{ kind: 'stands', standing: Standing } | { kind: 'closed', why: NotShown } | { kind: 'refused', refusal: Refusal }} CommandsAnswer */

const FAULTS = Object.freeze(/** @type {const} */ (['empty', 'long', 'character', 'twice', 'many', 'none_left', 'was', 'in_file']));
const PATH_FAULTS = Object.freeze(/** @type {const} */ (['empty', 'long', 'absolute', 'character', 'part', 'gits_own']));

/** @type {readonly Part[]} */
export const PARTS = Object.freeze(/** @type {const} */ (['prepare', 'checks', 'before_push', 'clean_up', 'commands', 'variables', 'copy']));

/** What `each` answers for every part. @template T @param {(part: Part) => T} each @returns {Record<Part, T>} */
export const ofEach = (each) => ({
  prepare: each('prepare'),
  checks: each('checks'),
  before_push: each('before_push'),
  clean_up: each('clean_up'),
  commands: each('commands'),
  variables: each('variables'),
  copy: each('copy'),
});

/** @type {import('./shape.js').Parse<Words>} */
const named = (value, path) => {
  const raw = record(value, path);
  return { name: text(raw.name, `${path}.name`), text: text(raw.command, `${path}.command`) };
};

/** @type {import('./shape.js').Parse<Words>} */
const single = (value, path) => ({ name: null, text: text(value, path) });

/** @type {Readonly<Record<Part, import('./shape.js').Parse<Words>>>} */
const ROWS = Object.freeze({
  prepare: named, checks: named, before_push: named, clean_up: named, commands: single, variables: single, copy: single,
});

/** @param {Part} part @returns {import('./shape.js').Parse<readonly Words[] | null>} */
const rowsOf = (part) => oneWay(/** @type {Record<string, (rest: unknown, path: string) => readonly Words[] | null>} */ ({
  rows: list(ROWS[part]),
  in_file: () => null,
}));

/** @type {import('./shape.js').Parse<Standing>} */
const standing = (value, path) => {
  const raw = record(value, path);
  return {
    parts: ofEach((part) => rowsOf(part)(raw[part], `${path}.${part}`)),
    digest: text(raw.digest, `${path}.digest`),
    made: list(text)(raw.made, `${path}.made`),
  };
};

/** @type {import('./shape.js').Parse<Place>} */
export const place = (value, path) => {
  const raw = record(value, path);
  return {
    part: oneOf(PARTS)(raw.part, `${path}.part`),
    row: nullable(count)(raw.row, `${path}.row`),
    field: nullable(oneOf(/** @type {const} */ (['name', 'command', 'was'])))(raw.field, `${path}.field`),
  };
};

/** @type {import('./shape.js').Parse<Fault>} */
export const fault = (value, path) => (typeof value === 'string'
  ? oneOf(FAULTS)(value, path)
  : oneWay({ path: (rest, at) => /** @type {const} */ (`path_${oneOf(PATH_FAULTS)(rest, at)}`) })(value, path));

/** @type {import('./shape.js').Parse<RunInTheWay>} */
export const inTheWay = (value, path) => {
  const raw = record(value, path);
  return {
    run: text(raw.run, `${path}.run`),
    why: oneOf(/** @type {const} */ (['compares', 'led_by_an_older_yw']))(raw.why, `${path}.why`),
  };
};

/** @type {import('./shape.js').Parse<Refusal>} */
const refusal = oneWay(/** @type {Record<string, (rest: unknown, path: string) => Refusal>} */ ({
  changed: (rest, path) => ({ is: 'changed', standing: standing(rest, path) }),
  field: (rest, path) => {
    const raw = record(rest, path);
    return { is: 'field', place: place(raw.place, `${path}.place`), why: fault(raw.why, `${path}.why`) };
  },
  runs_at_work: (rest, path) => ({ is: 'runs_at_work', runs: list(inTheWay)(record(rest, path).runs, `${path}.runs`) }),
  linked: () => ({ is: 'linked' }),
  not_written: () => ({ is: 'not_written' }),
}));

/** @type {import('./shape.js').Parse<CommandsAnswer>} */
const aboutCommands = oneWay(/** @type {Record<string, (rest: unknown, path: string) => CommandsAnswer>} */ ({
  stands: (rest, path) => ({ kind: 'stands', standing: standing(rest, path) }),
  closed: (rest, path) => ({ kind: 'closed', why: oneOf(/** @type {const} */ (['no_file', 'unusable']))(rest, path) }),
  refused: (rest, path) => ({ kind: 'refused', refusal: refusal(rest, path) }),
}));

/** @type {import('./shape.js').Parse<CommandsAnswer>} */
const answer = oneWay(/** @type {Record<string, (rest: unknown, path: string) => CommandsAnswer>} */ ({
  commands: aboutCommands,
  not_understood: () => ({ kind: 'closed', why: 'not_understood' }),
}));

/**
 * What the machine answered under its seal.
 * @param {unknown} opened the parsed JSON
 * @returns {CommandsAnswer}
 * @throws {import('./shape.js').ContractError} when the answer is not of that shape
 */
export const parseCommandsAnswer = (opened) => answer(opened, '$');
