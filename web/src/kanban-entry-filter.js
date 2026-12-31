// @ts-check
/**
 * Which of a run's entries a person asked to see: those of a group, those that hold the words they look
 * for, and their own words among them. Pure, so it is proven without a page.
 */

/** @typedef {import('./kanban-entries.js').Edit} Edit */
/** @typedef {import('./kanban-entries.js').Entry} Entry */
/** @typedef {import('./kanban-entries.js').What} What */
/** @typedef {import('./kanban-steps.js').StepText} StepText */

/**
 * @template {What['kind']} K
 * @typedef {import('./kanban-entries.js').WhatOf<K>} WhatOf
 */

/** What a person can ask to see of a run. @typedef {'all' | 'messages' | 'commands' | 'files' | 'helpers'} Group */

/** @type {Readonly<Record<import('./kanban-steps.js').ToolKind, Group | null>>} */
const GROUP_OF_TOOL = Object.freeze({ read: 'files', search: 'files', edit: 'files', run: 'commands', web: null, other: null });

/**
 * The group each kind of entry belongs to; `null` for one that is in none and shows only among
 * everything.
 * @type {Readonly<Record<Exclude<What['kind'], 'call'>, Group | null>>}
 */
const GROUP_OF = Object.freeze({
  state: null,
  said: 'messages',
  review: 'messages',
  not_reviewed: 'messages',
  thought: 'messages',
  plan: 'messages',
  edit: 'files',
  helper: 'helpers',
  task: 'messages',
  result: 'messages',
  check: 'commands',
  asked: 'messages',
  told: 'messages',
  went_back: null,
  cut: null,
  lost: null,
});

/** The kinds that divide the others, so they stay in sight whatever group is asked for. @type {ReadonlySet<What['kind']>} */
const DIVIDERS = new Set(/** @type {const} */ (['state', 'went_back', 'cut', 'lost']));

/** @param {What} what @returns {Group | null} */
const groupOf = (what) => (what.kind === 'call' ? GROUP_OF_TOOL[what.does] : GROUP_OF[what.kind]);

/** @param {StepText | null | undefined} text @returns {string[]} */
const wordsOf = (text) => (text === null || text === undefined ? [] : [text.start, text.end]);

/** @param {Edit} edit */
const wordsOfEdit = ({ path, diff }) => [path, ...wordsOf(diff)];

/**
 * The words each kind of entry is found by.
 * @type {{ [K in What['kind']]: (what: WhatOf<K>) => string[] }}
 */
const WORDS = {
  state: () => [],
  said: ({ text }) => wordsOf(text),
  review: ({ review }) => review.findings.flatMap(({ path, line, text }) => [`${path}:${line}`, ...wordsOf(text)]),
  not_reviewed: () => [],
  thought: ({ text }) => wordsOf(text),
  plan: ({ entries }) => entries.map(({ text }) => text),
  call: ({ tool, title, input, answer, edits }) => [tool, title, ...wordsOf(input), ...wordsOf(answer?.output), ...edits.flatMap(wordsOfEdit)],
  edit: ({ edit }) => wordsOfEdit(edit),
  helper: ({ role, title, end }) => [role, title, ...wordsOf(end?.summary)],
  task: ({ text }) => wordsOf(text),
  result: ({ text }) => wordsOf(text),
  check: ({ name, output }) => [name, ...wordsOf(output)],
  asked: ({ text }) => wordsOf(text),
  told: ({ text }) => wordsOf(text),
  went_back: ({ reply }) => wordsOf(reply),
  cut: () => [],
  lost: () => [],
};

/**
 * @template {What['kind']} K
 * @param {WhatOf<K>} what
 * @param {string} words in lower case
 * @returns {boolean}
 */
function holds(what, words) {
  return WORDS[what.kind](what).some((text) => text.toLowerCase().includes(words));
}

/**
 * What a person asked to see: a group of entries, and words to find in them.
 * @typedef {{ group: Group, find: string }} Asked
 */

/**
 * The entries that are the person's own words to the agent, by their numbers.
 * @param {readonly Entry[]} entries
 * @returns {readonly number[]}
 */
export const ownWordsOf = (entries) => entries.flatMap(({ seq, what }) => (what.kind === 'told' ? [seq] : []));

/**
 * Whether anything is left out of what a person sees.
 * @param {Asked} asked
 * @returns {boolean}
 */
export const isNarrowed = ({ group, find }) => group !== 'all' || find.trim() !== '';

/**
 * The entries a person asked to see.
 * @param {readonly Entry[]} entries
 * @param {Asked} asked
 * @returns {readonly Entry[]}
 */
export function seenOf(entries, { group, find }) {
  const words = find.trim().toLowerCase();
  return entries.filter(({ what }) => (
    words === '' && (group === 'all' || DIVIDERS.has(what.kind) || groupOf(what) === group)
  ) || (words !== '' && (group === 'all' || groupOf(what) === group) && holds(what, words)));
}

/**
 * How many entries each group has.
 * @param {readonly Entry[]} entries
 * @returns {ReadonlyMap<Group, number>}
 */
export function groupSizes(entries) {
  /** @type {Map<Group, number>} */
  const sizes = new Map();
  for (const { what } of entries) {
    const group = groupOf(what);
    if (group !== null) {
      sizes.set(group, (sizes.get(group) ?? 0) + 1);
    }
  }
  return sizes;
}
