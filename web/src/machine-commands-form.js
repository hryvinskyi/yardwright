// @ts-check
/**
 * The form that changes what the runs of a machine execute: what a person typed into it, beside what the
 * file of the machine says. Pure, so that what is asked of the machine is proven without a page.
 *
 * A row keeps its key while others come, go and change places, so a place of the form names it by that:
 * `checks.r3.name`, or `checks` for the part as a whole. What a row was made of is told to the machine by
 * its place in the file, `was`: a remark there and what this form does not show stay with their row.
 */

import { PARTS, ofEach } from './machine-commands.js';

/** @typedef {import('./machine-commands.js').Part} Part */
/** @typedef {import('./machine-commands.js').Words} Words */
/** @typedef {import('./machine-commands.js').Standing} Standing */
/** @typedef {import('./machine-commands.js').Fault} Fault */

/** A row as it is typed; `was` is the row of the file it is made of, from 0, `null` for a new one. @typedef {Words & { key: string, was: number | null }} TypedRow */

/** What a person typed into each part; `null` for one that only the file changes. @typedef {Readonly<Record<Part, readonly TypedRow[] | null>>} TypedParts */

/**
 * A form: how the commands stood when they were last read, and what is typed. `hasMoved`: they changed
 * after the person began, so they look their words over beside what the file says now.
 * @typedef {{ standing: Standing, typed: TypedParts, hasMoved: boolean }} CommandsForm
 */

/**
 * What a part takes: whether its rows have names, the most rows, the longest text of a row in bytes, and
 * what no text of it has.
 * @typedef {{ isNamed: boolean, most: number, bytes: number, unfit: RegExp | null }} Bounds
 */

/** @type {Bounds} */
const NAMED = Object.freeze({ isNamed: true, most: 20, bytes: 1000, unfit: /[^\P{Cc}\n]/u });

/**
 * The bounds of the form, which are those the machine holds what it is asked to. It judges every change
 * again; here they are said before one is sent. Which paths can be copied the machine alone tells.
 * @type {Readonly<Record<Part, Bounds>>}
 */
export const BOUNDS = Object.freeze({
  prepare: NAMED,
  checks: NAMED,
  before_push: NAMED,
  clean_up: NAMED,
  commands: { isNamed: false, most: 50, bytes: 200, unfit: /\p{Cc}/u },
  variables: { isNamed: false, most: 50, bytes: 100, unfit: /[^A-Za-z0-9_]|^[0-9]/ },
  copy: { isNamed: false, most: 50, bytes: 1024, unfit: null },
});

/** The longest name of a command, in characters. */
export const NAME_CHARS = 60;

/** Whether a part with so many rows takes no more. @param {Part} part @param {number} rows */
export const isFull = (part, rows) => rows >= BOUNDS[part].most;

/** Whether two rows say the same. @param {Words} one @param {Words} other */
export const isSame = (one, other) => one.name === other.name && one.text === other.text;

/** A key that no row of these has. @param {readonly TypedRow[]} rows */
const nextKey = (rows) => `r${Math.max(0, ...rows.map(({ key }) => Number(key.slice(1)))) + 1}`;

/** The rows with one more, last. @param {readonly TypedRow[]} rows @param {Omit<TypedRow, 'key'>} row @returns {readonly TypedRow[]} */
export const withLast = (rows, row) => [...rows, { key: nextKey(rows), ...row }];

/** What a part says that nothing was typed into. @param {readonly Words[] | null} rows @returns {readonly TypedRow[] | null} */
export const untouched = (rows) => rows?.reduce((all, words, was) => withLast(all, { ...words, was }), /** @type {readonly TypedRow[]} */ ([])) ?? null;

/** @param {Standing} standing @returns {CommandsForm} */
export const formOf = (standing) => ({ standing, typed: ofEach((part) => untouched(standing.parts[part])), hasMoved: false });

/** What was typed with the rows of one part changed. @param {TypedParts} typed @param {Part} part @param {(rows: readonly TypedRow[]) => readonly TypedRow[]} change @returns {TypedParts} */
const inPart = (typed, part, change) => {
  const rows = typed[part];
  return rows === null ? typed : { ...typed, [part]: change(rows) };
};

/** What was typed with an empty row more at the end of a part. @param {TypedParts} typed @param {Part} part */
export const withRow = (typed, part) => inPart(typed, part, (rows) => withLast(rows, { was: null, name: BOUNDS[part].isNamed ? '' : null, text: '' }));

/** @param {TypedParts} typed @param {Part} part @param {string} key */
export const withoutRow = (typed, part, key) => inPart(typed, part, (rows) => rows.filter((row) => row.key !== key));

/** What was typed with other words in a row. @param {TypedParts} typed @param {Part} part @param {string} key @param {{ name?: string, text?: string }} words */
export const withWords = (typed, part, key, words) => inPart(typed, part, (rows) => rows.map((row) => (row.key === key ? { ...row, ...words } : row)));

/**
 * What was typed with a row one place up, or down; at the end of its part it stays where it is.
 * @param {TypedParts} typed
 * @param {Part} part
 * @param {string} key
 * @param {-1 | 1} by
 */
export const withMoved = (typed, part, key, by) => inPart(typed, part, (rows) => {
  const at = rows.findIndex((one) => one.key === key);
  const [row, other] = [rows[at], rows[at + by]];
  return row === undefined || other === undefined
    ? rows
    : rows.map((one) => (one === row ? other : one === other ? row : one));
});

/** The rows of a part as the request writes them. @param {readonly TypedRow[]} rows */
const asked = (rows) => rows.map(({ was, name, text }) => (name === null ? { was, text } : { was, name, command: text }));

/** The parts in which something else is typed than the file says. @param {CommandsForm} form @returns {readonly { part: Part, rows: readonly TypedRow[] }[]} */
const changed = ({ standing, typed }) => PARTS.flatMap((part) => {
  const [rows, set] = [typed[part], untouched(standing.parts[part])];
  return rows === null || set === null || JSON.stringify(asked(rows)) === JSON.stringify(asked(set)) ? [] : [{ part, rows }];
});

/** What is asked of the machine, as the request writes it: the parts that change, each with all its rows in their order. @param {CommandsForm} form */
export const wantedOf = (form) => Object.fromEntries(changed(form).map(({ part, rows }) => [part, asked(rows)]));

/** @param {CommandsForm} form */
export const asksNothing = (form) => changed(form).length === 0;

/** What a text breaks by itself; `null` for one that can stand. @param {string} text @param {boolean} isLong @param {RegExp | null} unfit @returns {Fault | null} */
const faultOf = (text, isLong, unfit) => {
  if (/^\p{White_Space}*$/u.test(text)) {
    return 'empty';
  }
  if (isLong) {
    return 'long';
  }
  return unfit?.test(text) ? 'character' : null;
};

/** @param {string} text */
const bytesIn = (text) => new TextEncoder().encode(text).length;

/** Something that cannot be so: the place, the part it is in, and the rule it breaks. @typedef {{ place: string, part: Part, fault: Fault }} Stop */

/**
 * The first rule that the rows of a part break.
 * @param {Part} part
 * @param {readonly TypedRow[]} rows
 * @returns {Stop | null}
 */
function stopIn(part, rows) {
  const { most, bytes, unfit } = BOUNDS[part];
  if (rows.length > most) {
    return { place: part, part, fault: 'many' };
  }
  if (part === 'checks' && rows.length === 0) {
    return { place: part, part, fault: 'none_left' };
  }
  const told = rows.flatMap((row, at) => {
    const before = rows.slice(0, at);
    const name = row.name === null ? null : faultOf(row.name, [...row.name].length > NAME_CHARS, /\p{Cc}/u);
    const text = faultOf(row.text, bytesIn(row.text) > bytes, unfit);
    const isTwice = before.some((one) => (row.name === null ? one.text === row.text : one.name === row.name));
    const [ofName, ofText] = row.name === null ? [null, text ?? (isTwice ? 'twice' : null)] : [name ?? (isTwice ? 'twice' : null), text];
    return [
      { place: `${part}.${row.key}.name`, part, fault: ofName },
      { place: `${part}.${row.key}.text`, part, fault: ofText },
    ];
  });
  const first = told.find(({ fault }) => fault !== null);
  return first === undefined || first.fault === null ? null : { ...first, fault: first.fault };
}

/** The first thing beyond the bounds of the form in the parts that change. @param {CommandsForm} form @returns {Stop | null} */
export const stopOf = (form) => changed(form).map(({ part, rows }) => stopIn(part, rows)).find((stop) => stop !== null) ?? null;

/**
 * The place in the form of what the machine names in the request that was made of it.
 * @param {TypedParts} typed
 * @param {import('./machine-commands.js').Place} place
 */
export const placeOf = (typed, { part, row, field }) => {
  const at = row === null ? undefined : typed[part]?.[row];
  return at === undefined ? part : `${part}.${at.key}.${at.name === null || field === 'command' ? 'text' : 'name'}`;
};

/** Whether the form shows a place. @param {TypedParts} typed @param {string} place */
export const isShown = (typed, place) => PARTS.some((part) => place === part
  || (typed[part]?.some(({ key, name }) => place === `${part}.${key}.text` || (name !== null && place === `${part}.${key}.name`)) ?? false));

/**
 * Whether the file starts to say what no older yw can read: such a yw refuses the whole file.
 * @param {CommandsForm} form
 */
export const isNewToOlder = ({ standing: { parts }, typed }) => (/** @type {const} */ (['clean_up', 'copy']))
  .some((part) => parts[part]?.length === 0 && (typed[part]?.length ?? 0) > 0);
