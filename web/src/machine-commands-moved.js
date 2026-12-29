// @ts-check
/**
 * A form whose commands changed on the machine after the person began: what they typed is brought together
 * with what the file says now, and that is told beside it. Pure.
 */

import { PARTS, ofEach } from './machine-commands.js';
import { isSame, untouched, withLast } from './machine-commands-form.js';
import { NOT_SHOWN } from './machine-form-words.js';

/** @typedef {import('./machine-commands.js').Words} Words */
/** @typedef {import('./machine-commands-form.js').TypedRow} TypedRow */
/** @typedef {import('./machine-commands-form.js').CommandsForm} CommandsForm */

/** How a row is known again, the surest way first. @type {readonly ((one: Words, other: Words) => boolean)[]} */
const KNOWN_BY = [isSame, (one, other) => one.name !== null && one.name === other.name, (one, other) => one.text === other.text];

/**
 * Where each row of a file is in what it says now; `null` for one that is there no more. No two are the
 * same row.
 * @param {readonly Words[]} before
 * @param {readonly Words[]} now
 * @returns {readonly (number | null)[]}
 */
function whereNow(before, now) {
  /** @type {Map<number, number>} */
  const found = new Map();
  for (const isKnown of KNOWN_BY) {
    before.forEach((row, was) => {
      const at = now.findIndex((one, index) => isKnown(row, one) && ![...found.values()].includes(index));
      if (!found.has(was) && at !== -1) {
        found.set(was, at);
      }
    });
  }
  return before.map((_, was) => found.get(was) ?? null);
}

/**
 * The rows as the person has them once the part changed. One they did not type into says what the file says
 * now, and is gone with it; one they did keeps their words. A row they added that the file got meanwhile is
 * that one, and any other new row of the file is there too, last.
 * @param {readonly TypedRow[]} typed
 * @param {readonly Words[]} before
 * @param {readonly Words[]} now
 * @returns {readonly TypedRow[]}
 */
function rowsMoved(typed, before, now) {
  const where = whereNow(before, now);
  const mine = typed.flatMap((row) => {
    const at = row.was === null ? null : where[row.was] ?? null;
    const origin = row.was === null ? undefined : before[row.was];
    if (origin === undefined || !isSame(row, origin)) {
      return [{ ...row, was: at }];
    }
    const next = at === null ? undefined : now[at];
    return next === undefined ? [] : [{ ...row, ...next, was: at }];
  });
  return now.reduce((rows, words, at) => {
    if (where.includes(at)) {
      return rows;
    }
    const added = rows.find((row) => row.was === null && isSame(row, words));
    return added === undefined ? withLast(rows, { ...words, was: at }) : rows.map((row) => (row === added ? { ...row, was: at } : row));
  }, /** @type {readonly TypedRow[]} */ (mine));
}

/** Whether nothing was typed into a part. @param {readonly TypedRow[] | null} rows @param {readonly Words[] | null} before */
const isUntouched = (rows, before) => JSON.stringify(rows?.map(({ was, name, text }) => [was, name, text])) === JSON.stringify(before?.map(({ name, text }, was) => [was, name, text]));

/**
 * What a person typed when the commands changed after they began: their rows in each part they typed into,
 * and the file's own in every other. What they typed into a part that only the file changes now stands,
 * and is asked for no more.
 * @param {CommandsForm} form
 * @param {import('./machine-commands.js').Standing} standing how the commands stand now
 * @returns {CommandsForm}
 */
export const movedTo = ({ standing: { parts: before }, typed }, standing) => ({
  standing,
  hasMoved: true,
  typed: ofEach((part) => {
    const [mine, was, now] = [typed[part], before[part], standing.parts[part]];
    if (mine === null || was === null || isUntouched(mine, was)) {
      return untouched(now);
    }
    return now === null ? mine : rowsMoved(mine, was, now);
  }),
});

/** Rows as they are told in one text, each on lines of its own. @param {readonly Words[]} rows */
export const rowsSaid = (rows) => rows.map(({ name, text }) => (name === null ? text : `${name}: ${text}`)).join('\n');

/**
 * What the file says now in each part where something else is typed; nothing while it is the one the person
 * began with.
 * @param {CommandsForm} form
 * @returns {ReadonlyMap<string, string>}
 */
export const fileSays = ({ standing: { parts }, typed, hasMoved }) => new Map(PARTS.flatMap((part) => {
  const [mine, its] = [typed[part], parts[part]];
  if (!hasMoved || mine === null || isUntouched(mine, its)) {
    return [];
  }
  return [[part, its === null ? NOT_SHOWN : rowsSaid(its) || 'nothing']];
}));
