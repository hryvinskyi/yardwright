// @ts-check
/** What the line under the files a person can call says: whose they are, or why there are none. */

import { LISTEN } from './kanban-control.js';

/**
 * How the files stand, and what each standing is about: the machine is asked; it named them, or named some
 * and too little is typed to look among the rest; it did not answer in time; it could not make the list;
 * the server was not reached; or no machine can be asked.
 * @typedef {{
 *   asking: { host: string },
 *   there: { host: string },
 *   some: { host: string },
 *   silent: { host: string },
 *   unlisted: { host: string },
 *   unreached: {},
 *   deaf: {},
 *   unheard: { repositories: readonly string[] },
 *   old: { host: string },
 *   unnamed: {},
 *   several: {},
 * }} Facts
 */

/** @template {keyof Facts} [K=keyof Facts] @typedef {{ [S in K]: { is: S } & Facts[S] }[K]} Standing */

/** @type {Readonly<{ [S in keyof Facts]: (facts: Facts[S]) => string }>} */
const SAYS = Object.freeze({
  asking: ({ host }) => `Looking at the files on ${host}…`,
  there: ({ host }) => `Files on ${host}`,
  some: ({ host }) => `Some of the files on ${host}. Type 3 letters to look among all of them.`,
  silent: ({ host }) => `No files: ${host} did not answer.`,
  unlisted: ({ host }) => `No files: ${host} could not list them.`,
  unreached: () => 'No files: the server could not be reached.',
  deaf: () => `No files: nothing listens on your machine. Run ${LISTEN} there.`,
  unheard: ({ repositories }) => `No files: none of your machines listens for ${repositories.join(' or ')}.`,
  old: ({ host }) => `No files: the yw on ${host} is too old.`,
  unnamed: () => 'No files: this item names no repository.',
  several: () => 'No files: this item is in more than one repository.',
});

/** @template {keyof Facts} K @param {Standing<K>} standing */
export const lineOf = (standing) => SAYS[standing.is](standing);
