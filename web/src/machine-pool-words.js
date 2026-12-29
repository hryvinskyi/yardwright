// @ts-check
/**
 * What the form of the pool of a machine calls things, how it says that something cannot be so, and how it
 * tells how far the worktrees are. Pure.
 */

import { IN_FILE } from './machine-form-words.js';
import { BYTES, MOST, NAME_CHARS, isCommand } from './machine-pool-form.js';

/** @typedef {import('./machine-pool.js').Field} Field */
/** @typedef {import('./machine-pool.js').Fault} Fault */
/** @typedef {import('./machine-pool.js').Defaults} Defaults */

/** What a field is called. @type {Readonly<Record<Field, string>>} */
export const LABELS = Object.freeze({
  count: 'How many worktrees',
  prepare: 'Make one ready',
  reset: 'Bring one back',
  idle: 'Stop what one left running',
  idle_after: 'After how long',
  root: 'Folder',
  prefix: 'Names begin with',
  base: 'Begin from',
});

/** What a field is. @type {Readonly<Record<Field, string>>} */
const HINTS = Object.freeze({
  count: `From 1 to ${MOST}. Each run works in one of them, and nobody else does meanwhile.`,
  prepare: 'The command that makes a new worktree ready to work in.',
  reset: 'The command that brings a used worktree back to where work begins, before somebody takes it again.',
  idle: 'The command for a worktree that nobody took for a while.',
  idle_after: 'How long nobody took it, such as 45m or 1h30m.',
  root: 'Where the worktrees live, outside the checkout.',
  prefix: 'The number of each comes after this.',
  base: 'The branch or commit a worktree is brought back to.',
});

/** What stands in a field while it is empty: what holds then. @param {Field} field @param {Defaults} defaults @returns {string | undefined} */
export const placeholderOf = (field, defaults) => (field === 'root' || field === 'prefix' || field === 'base' || field === 'idle_after' ? defaults[field] ?? undefined : undefined);

/** What holds when nothing is typed into a field that can stay empty. @param {Field} field @param {Defaults} defaults */
const whenEmpty = (field, defaults) => {
  const holds = placeholderOf(field, defaults);
  if (holds !== undefined) {
    return ` When empty: ${holds}`;
  }
  return field === 'idle' ? ' When empty, nothing is stopped.' : field === 'root' ? ' The checkout has no name to put one beside, so write one.' : '';
};

/**
 * What is said of a field beside it.
 * @param {Field} field
 * @param {Defaults} defaults
 * @param {boolean} isShown whether something can be typed there
 */
export const hintOf = (field, defaults, isShown) => `${HINTS[field]}${isShown ? whenEmpty(field, defaults) : ''}`;

/** @type {Readonly<Record<Exclude<Fault, 'empty' | 'character'>, string>>} */
const FAULTS = Object.freeze({
  long: `This is longer than ${BYTES} bytes.`,
  range: `A pool has 1 to ${MOST} worktrees.`,
  no_names: `A name has small letters, digits, ., _ and -, and begins with a letter or a digit. With its number it has at most ${NAME_CHARS} characters.`,
  no_duration: 'Write a time above zero, such as 45m or 1h30m.',
  no_ref: 'Write one branch or commit without spaces. It does not begin with -.',
  inside_checkout: 'The folder cannot be the checkout or lie inside it.',
  around_checkout: 'The checkout lies inside this folder. Choose one beside the checkout.',
  no_parent: 'The folder above this one is not there. Make it on the machine, or choose another.',
  not_writable: 'yw can write nothing there. Choose another folder.',
  in_file: IN_FILE,
});

/** Why a field cannot be so. @param {Field} field @param {Fault} fault */
export const faultSaid = (field, fault) => {
  if (fault === 'empty') {
    return field === 'count' ? 'Write how many.' : field === 'root' ? 'Write a folder.' : 'Write a command. There is no pool without it.';
  }
  if (fault === 'character') {
    return isCommand(field) ? 'Besides new lines, a command has no control characters, such as a tab.' : 'This is one line, without control characters.';
  }
  return FAULTS[fault];
};

/** How far the worktrees of a pool are; `isTold` is whether the machine said so when it was last asked. @typedef {{ count: number, ready: number, isPreparing: boolean, isTold: boolean }} Progress */

/**
 * How far the worktrees are, and what a person does where they do not get ready.
 * @param {Progress} progress
 * @returns {{ words: string, remedy: import('./kanban-start.js').Remedy | null }}
 */
export function standsSaid({ count, ready, isPreparing, isTold }) {
  const doubt = isTold ? '' : ' The machine did not tell this when it was last asked, so it may be otherwise by now.';
  if (isPreparing) {
    return { words: `Worktrees are being prepared there. Ready so far: ${ready} of ${count}. A run takes only one that is ready.${doubt}`, remedy: null };
  }
  if (ready >= count) {
    return { words: `${count === 1 ? 'The one worktree is' : `All ${count} worktrees are`} ready.${doubt}`, remedy: null };
  }
  return {
    words: `Not ready: ${count - ready} of ${count} worktrees. None is being prepared now. Run yw worktree prepare there with a name to prepare that one again.${doubt}`,
    remedy: { words: 'To see which ones, and why any of them failed:', command: 'yw worktree list' },
  };
}
