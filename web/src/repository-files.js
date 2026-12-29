// @ts-check
/**
 * The files of a repository a person calls by `@` while they write, as a machine that has the repository
 * named them: which are offered for what is typed, what is put into a field for one, and when the machine
 * is asked again. Pure, so a test reaches it without a page.
 */

import { nameAsKept } from './saved-texts.js';

/**
 * What a machine named.
 * @typedef {object} KnownFiles
 * @property {readonly string[]} names paths, in the machine's order
 * @property {boolean} whole whether these are all the files there are for `sought`
 * @property {string} sought the word the machine was asked with; empty for every file
 * @property {number} at when it answered, in milliseconds
 */

/** A file as it is offered; the folder of one at the root is empty. @typedef {{ path: string, name: string, folder: string }} RepositoryFile */

/** How many files are offered. */
const MOST = 10;

/**
 * Whether a file is of one group of those found. Its name, its path and the word are as names are compared.
 * @typedef {(file: { name: string, path: string }, sought: string) => boolean} Group
 */

/** The groups of the files a word finds, the one offered first ahead. @type {readonly Group[]} */
const BY_NAME = [
  ({ name }, sought) => name.startsWith(sought),
  ({ name }, sought) => name.includes(sought),
  ({ path }, sought) => path.includes(sought),
];

/** Those of a word with a slash, which only a path can have. @type {readonly Group[]} */
const BY_PATH = [
  ({ path }, sought) => path.startsWith(sought),
  ({ path }, sought) => path.includes(sought),
];

/** @param {string} path @returns {RepositoryFile} */
const fileAt = (path) => {
  const slash = path.lastIndexOf('/');
  return { path, name: path.slice(slash + 1), folder: path.slice(0, Math.max(slash, 0)) };
};

/**
 * The files a typed word can mean, whatever the case of its letters: group by group, and within one in the
 * machine's order. An answer is shown however old it is.
 * @param {KnownFiles | null} known
 * @param {string} typed
 * @returns {readonly RepositoryFile[]}
 */
export function filesFor(known, typed) {
  const sought = nameAsKept(typed);
  const groups = sought.includes('/') ? BY_PATH : BY_NAME;
  return (known?.names ?? [])
    .map((path) => {
      const file = fileAt(path);
      const compared = { name: nameAsKept(file.name), path: nameAsKept(path) };
      return { file, group: groups.findIndex((holds) => holds(compared, sought)) };
    })
    .filter(({ group }) => group !== -1)
    .sort((one, other) => one.group - other.group)
    .slice(0, MOST)
    .map(({ file }) => file);
}

/**
 * What is put into a field for a file: its path, exactly as the machine named it, written as Markdown
 * writes code. A path with backticks of its own takes a fence one longer than its longest run of them,
 * with a space on each side so that the fence and the path stay apart.
 * @param {string} path
 */
export function wordsFor(path) {
  const runs = path.match(/`+/g);
  if (runs === null) {
    return `\`${path}\``;
  }
  const fence = '`'.repeat(Math.max(...runs.map((run) => run.length)) + 1);
  return `${fence} ${path} ${fence}`;
}

/**
 * What is put in for a file after what stands before its `@`: behind a backtick the person has begun the
 * code themselves, so the path goes in as it is.
 * @param {string} before the character there, if any
 * @param {string} path
 */
export const wordsAfter = (before, path) => (before === '`' ? path : wordsFor(path));

/** How long an answer is taken for what there is, in milliseconds. */
const FRESH_MS = 60_000;

/** From how many typed characters the machine is asked with them, and how many of them it is sent. */
const ENOUGH = 3;
const LONGEST = 200;

/** Whether enough is typed to have the machine look among all its files. @param {string} typed */
export const isEnough = (typed) => [...typed].length >= ENOUGH;

/**
 * Whether what is known answers what is typed: it has every file of a word the typed one holds, or it is
 * what the machine said to the very word that would be sent, which it would only say again.
 * @param {KnownFiles} known
 * @param {string} typed
 * @param {string} word what would be sent
 */
const answers = ({ whole, sought }, typed, word) => (whole
  ? nameAsKept(typed).includes(nameAsKept(sought))
  : nameAsKept(word) === nameAsKept(sought));

/**
 * The question to put to the machine now, or `null` for none. Only one question waits at a time.
 * @param {KnownFiles | null} known
 * @param {string} typed
 * @param {number} now in milliseconds
 * @param {boolean} waiting whether a question is on its way
 * @returns {{ sought: string } | null}
 */
export function toAsk(known, typed, now, waiting) {
  if (waiting) {
    return null;
  }
  if (known === null) {
    return { sought: '' };
  }
  const word = isEnough(typed) ? [...typed].slice(0, LONGEST).join('') : '';
  if (now - known.at > FRESH_MS) {
    // Where the whole repository fitted last time, a word would only leave some of its files out.
    return { sought: known.whole && known.sought === '' ? '' : word };
  }
  return answers(known, typed, word) ? null : { sought: word };
}
