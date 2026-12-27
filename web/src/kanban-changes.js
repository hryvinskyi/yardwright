// @ts-check
/**
 * What a run changed, as the server answers it (`GET /ui/api/runs/{run}/changes`), parsed: the commits
 * between which it is, the changed files with their lines, and how much of it there is in all. Pure:
 * nothing here reads or draws.
 */

import { ContractError, count, list, nullable, oneOf, record, text } from './shape.js';

/** What became of a file. @typedef {'added' | 'changed' | 'deleted'} ChangeKind */

/**
 * The lines of a file as git says them, or why there are none: git shows none, or they were left out.
 * @typedef {{ kind: 'text', text: string } | { kind: 'binary' } | { kind: 'left_out' }} Patch
 */

/**
 * @typedef {object} ChangedFile
 * @property {string} path
 * @property {string | null} from where it was before, when it was moved
 * @property {ChangeKind} kind
 * @property {number} added how many lines are new
 * @property {number} removed how many are gone
 * @property {Patch} patch
 */

/** How many files and lines were changed. @typedef {{ files: number, added: number, removed: number }} Tally */

/**
 * @typedef {object} Changes
 * @property {string} base the commit the work goes from
 * @property {string} head the last commit of the work
 * @property {readonly ChangedFile[]} files
 * @property {Tally} tally the files that are not named included
 */

/** How many characters of a commit are shown. */
const SHORT = 8;

/** The name of a commit as people read it. @param {string} commit */
export const shortCommit = (commit) => commit.slice(0, SHORT);

/** @type {import('./shape.js').Parse<Patch>} */
const patch = (value, path) => {
  if (value === 'binary' || value === 'left_out') {
    return { kind: value };
  }
  return { kind: 'text', text: text(record(value, path).text, `${path}.text`) };
};

/** @type {import('./shape.js').Parse<ChangedFile>} */
const file = (value, path) => {
  const raw = record(value, path);
  return {
    path: text(raw.path, `${path}.path`),
    from: nullable(text)(raw.from, `${path}.from`),
    kind: oneOf(/** @type {const} */ (['added', 'changed', 'deleted']))(raw.kind, `${path}.kind`),
    added: count(raw.added, `${path}.added`),
    removed: count(raw.removed, `${path}.removed`),
    patch: patch(raw.patch, `${path}.patch`),
  };
};

/** @type {import('./shape.js').Parse<Tally>} */
export const tally = (value, path) => {
  const raw = record(value, path);
  return {
    files: count(raw.files, `${path}.files`),
    added: count(raw.added, `${path}.added`),
    removed: count(raw.removed, `${path}.removed`),
  };
};

/**
 * What an answer says a run changed; `null` when nothing is kept of it.
 * @param {unknown} body the parsed JSON
 * @returns {Changes | null}
 * @throws {ContractError} when the answer is not of that shape
 */
export function parseChanges(body) {
  return nullable((value, path) => {
    const raw = record(value, path);
    return {
      base: text(raw.base, `${path}.base`),
      head: text(raw.head, `${path}.head`),
      files: list(file)(raw.files, `${path}.files`),
      tally: tally(raw.tally, `${path}.tally`),
    };
  })(record(body, '$').changes, '$.changes');
}

/**
 * The files whose path holds every word that is looked for, whatever its case.
 * @param {readonly ChangedFile[]} files
 * @param {string} find
 */
export function filesLike(files, find) {
  const words = find.toLowerCase().split(/\s+/).filter((word) => word !== '');
  return files.filter(({ path }) => words.every((word) => path.toLowerCase().includes(word)));
}

/**
 * The files by the directory they are in, in the order of the files.
 * @param {readonly ChangedFile[]} files
 * @returns {ReadonlyMap<string, readonly { name: string, file: ChangedFile }[]>}
 */
export function byDirectory(files) {
  /** @type {Map<string, { name: string, file: ChangedFile }[]>} */
  const directories = new Map();
  for (const one of files) {
    const cut = one.path.lastIndexOf('/');
    const directory = one.path.slice(0, Math.max(cut, 0));
    const inside = directories.get(directory) ?? [];
    inside.push({ name: one.path.slice(cut + 1), file: one });
    directories.set(directory, inside);
  }
  return directories;
}

/** How many changed lines of one file are shown unasked, and how many of all files together. */
const MANY = Object.freeze({ ofFile: 800, inAll: 5000 });

/**
 * The files that are folded until somebody opens them: those with very many changed lines, and those
 * that come after very many lines of others.
 * @param {readonly ChangedFile[]} files
 * @returns {ReadonlySet<string>}
 */
export function foldedAtFirst(files) {
  /** @type {Set<string>} */
  const folded = new Set();
  let shown = 0;
  for (const { path, added, removed } of files) {
    const lines = added + removed;
    if (lines > MANY.ofFile || shown + lines > MANY.inAll) {
      folded.add(path);
    } else {
      shown += lines;
    }
  }
  return folded;
}

/**
 * Which files are folded, with those that are new in `files` decided by how many lines there are: a file
 * that is looked at stays as it is when the run changes more.
 * @param {ReadonlyMap<string, boolean>} known what was decided, and what the person folded or opened
 * @param {readonly ChangedFile[]} files
 * @returns {ReadonlyMap<string, boolean>} `known` itself when no file is new
 */
export function foldsWith(known, files) {
  const unseen = files.filter(({ path }) => !known.has(path));
  if (unseen.length === 0) {
    return known;
  }
  const folded = foldedAtFirst(files);
  return new Map([...known, ...unseen.map(({ path }) => /** @type {const} */ ([path, folded.has(path)]))]);
}
