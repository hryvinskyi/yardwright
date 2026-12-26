// @ts-check
/**
 * What the change a run published is about, as its agent told it: parsed, cut into the parts a person
 * reads, and matched with the pull request that holds it. Every text of it is plain.
 */

import { pullRequest } from './kanban-references.js';
import { count, flag, list, nullable, record, text } from './shape.js';

/**
 * @typedef {object} Story
 * @property {string} title the change in one line; empty when nobody named it
 * @property {string | null} why why it is made
 * @property {readonly string[]} changes what a person who uses the project gets, one thing each
 * @property {readonly string[]} checks the names of the checks that passed, the first ones of many
 * @property {number} moreChecks how many passed beyond those named
 * @property {boolean} shared whether members other than the one who runs the work read it too
 * @property {import('./kanban-references.js').Named} pull the pull request that holds the change
 */

/**
 * A part of a story under its name: the text to read first, a list of texts, or one line.
 * @typedef {{ name: string, kind: 'lead' | 'list' | 'line', texts: readonly string[] }} Part
 */

/** @type {import('./shape.js').Parse<Story>} */
export const story = (value, path) => {
  const raw = record(value, path);
  return {
    title: text(raw.title, `${path}.title`),
    why: nullable(text)(raw.why, `${path}.why`),
    changes: list(text)(raw.changes, `${path}.changes`),
    checks: list(text)(raw.checks, `${path}.checks`),
    moreChecks: count(raw.more_checks, `${path}.more_checks`),
    shared: flag(raw.shared, `${path}.shared`),
    pull: pullRequest(raw.pull, `${path}.pull`),
  };
};

/**
 * What the story tells, in the order it is read. A part that would say nothing is not there.
 * @param {Story} told
 * @returns {readonly Part[]}
 */
export function tells({ why, changes, checks, moreChecks }) {
  const named = checks.join(', ');
  /** @type {readonly Part[]} */
  const parts = [
    { name: 'Why', kind: 'lead', texts: why === null ? [] : [why] },
    { name: 'What changed', kind: 'list', texts: changes },
    { name: 'Checked', kind: 'line', texts: checks.length === 0 ? [] : [moreChecks === 0 ? named : `${named} and ${moreChecks} more`] },
  ];
  return parts.filter(({ texts }) => texts.length > 0);
}

/**
 * The story an item is told by: that of the run started last among those whose story the reader is
 * told.
 * @param {readonly { story: Story | null }[]} runs the one started last first
 * @returns {Story | null}
 */
export const newestStory = (runs) => runs.find((run) => run.story !== null)?.story ?? null;

/**
 * Where the pull request of a story stands, in the words of the item's own list; `null` when the item
 * does not list it.
 * @param {Story} told
 * @param {import('./kanban-item.js').Item['pullRequests']} pullRequests
 * @returns {string | null}
 */
export const pullState = ({ pull }, pullRequests) => pullRequests.find(({ pr }) => pr.title === pull.title)?.state ?? null;
