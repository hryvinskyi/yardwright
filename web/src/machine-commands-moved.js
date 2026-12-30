// @ts-check
/**
 * A form whose commands changed on the machine after the person began: what they typed is brought together
 * with what the file says now, and that is told beside it. Pure.
 */

import { PARTS, ofEach } from './machine-commands.js';
import { isSame, rowsIn } from './machine-commands-form.js';
import { NOTHING, NOT_SHOWN } from './machine-form-words.js';
import { rowsMoved } from './machine-rows.js';

/** @typedef {import('./machine-commands.js').Words} Words */
/** @typedef {import('./machine-commands-form.js').TypedRow} TypedRow */
/** @typedef {import('./machine-commands-form.js').CommandsForm} CommandsForm */

/** @type {import('./machine-rows.js').Likeness<Words>} */
const LIKENESS = Object.freeze({
  knownBy: [isSame, (one, other) => one.name !== null && one.name === other.name, (one, other) => one.text === other.text],
  isSame,
  isAdded: isSame,
});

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
      return rowsIn(now);
    }
    return now === null ? mine : rowsMoved(LIKENESS, mine, was, now);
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
  return [[part, its === null ? NOT_SHOWN : rowsSaid(its) || NOTHING]];
}));
