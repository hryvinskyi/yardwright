// @ts-check
/**
 * Which files of a run's pull request conflict with its base: asking its machine, what each answer says,
 * and how a person settles them by hand.
 */

import { createAskDesk } from './kanban-ask-desk.js';
import { quoted } from './shell-words.js';
import { tr, trCount } from './translate.js';

/** @typedef {import('./kanban-machine-answer.js').Conflicts} Conflicts */

/** How long after an answer a machine that still reckons is asked again, in milliseconds. */
const SOON_MS = 1000;

/**
 * An answer in words: what it says, the files it names, that there are more of them, and whether something
 * conflicts.
 * @typedef {{ says: string, names: readonly string[], more: string | null, isClash: boolean }} ConflictWords
 */

/** Words that name no file. @param {string} says @param {boolean} [isClash] @returns {ConflictWords} */
const said = (says, isClash = false) => ({ says, names: [], more: null, isClash });

/** What is said while the machine has not told yet. @param {string} base */
export const lookingFor = (base) => tr('Looking which files conflict with {base}…', { base });

/**
 * @type {{ [S in Conflicts['standing']]: (conflicts: Extract<Conflicts, { standing: S }>, base: string) => ConflictWords }}
 */
const WORDS = {
  reckoning: (_, base) => said(lookingFor(base)),
  none: (_, base) => said(tr('Nothing conflicts: {base} merges into the branch as it is.', { base })),
  unnamed: (_, base) => said(tr('The branch conflicts with {base}, but git named no files.', { base }), true),
  in_files: ({ names, whole }, base) => ({
    says: whole ? trCount('1 file conflicts with {base}:', '{count} files conflict with {base}:', names.length, { base }) : tr('These files conflict with {base}:', { base }),
    names,
    more: whole ? null : tr('And more, which are not named here.'),
    isClash: true,
  }),
  unknown: ({ why }) => said(tr('Its machine cannot tell whether anything conflicts. {why}', { why })),
};

/**
 * What the machine of a run says of its conflicts.
 * @template {Conflicts['standing']} S
 * @param {Extract<Conflicts, { standing: S }>} conflicts
 * @param {string} base the branch the pull request goes into
 * @returns {ConflictWords}
 */
export const conflictWords = (conflicts, base) => WORDS[conflicts.standing](conflicts, base);

/**
 * How a person brings the base into the branch in a checkout of their own, step by step.
 * @param {{ branch: string, base: string }} names
 * @returns {readonly { words: string, command: string }[]}
 */
export const byHand = ({ branch, base }) => [
  {
    words: tr('In a checkout with nothing uncommitted:'),
    command: `git fetch origin && git switch --detach ${quoted(`origin/${branch}`)} && git merge ${quoted(`origin/${base}`)}`,
  },
  { words: tr('Settle the files and commit them. Then:'), command: `git push origin ${quoted(`HEAD:refs/heads/${branch}`)}` },
];

/**
 * @template H
 * @param {import('./kanban-ask-desk.js').AskDeps<H> & { onChange: () => void }} deps
 */
export const createConflicts = ({ onChange, ...deps }) => createAskDesk(deps, {
  wanted: () => ({ want: 'conflicts' }),
  read: (answer) => (answer.kind === 'conflicts' ? answer.conflicts : null),
  again: ({ standing }) => (standing === 'reckoning' ? SOON_MS : null),
  onChange,
});
