// @ts-check
/** What the line under the files a person can call says: whose they are, or why there are none. */

import { LISTEN } from './kanban-control.js';
import { tr, trAnyOf } from './translate.js';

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
  asking: ({ host }) => tr('Looking at the files on {host}…', { host }),
  there: ({ host }) => tr('Files on {host}', { host }),
  some: ({ host }) => tr('Some of the files on {host}. Type 3 letters to look among all of them.', { host }),
  silent: ({ host }) => tr('No files: {host} did not answer.', { host }),
  unlisted: ({ host }) => tr('No files: {host} could not list them.', { host }),
  unreached: () => tr('No files: the server could not be reached.'),
  deaf: () => tr('No files: nothing listens on your machine. Run {command} there.', { command: LISTEN }),
  unheard: ({ repositories }) => tr('No files: none of your machines listens for {repositories}.', { repositories: trAnyOf(repositories) }),
  old: ({ host }) => tr('No files: the yw on {host} is too old.', { host }),
  unnamed: () => tr('No files: this item names no repository.'),
  several: () => tr('No files: this item is in more than one repository.'),
});

/** @template {keyof Facts} K @param {Standing<K>} standing */
export const lineOf = (standing) => SAYS[standing.is](standing);
