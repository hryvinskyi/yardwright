// @ts-check
/** How the open pull request of a run differs from what the run knows of it, as its machine told. Pure. */

import { flag, nullable, record, text } from './shape.js';

/**
 * @typedef {object} Drift
 * @property {string | null} target the branch the pull request goes into on GitHub, when that is not the one the run
 *   keeps to
 * @property {string | null} head the commit its branch shows, when the run did not push it and nobody agreed to it, or
 *   the run cannot go back below it
 * @property {boolean} unpublished whether the run keeps work on its machine that the pull request does not show
 * @property {boolean} goesBack whether the run is still to go back to an earlier turn, which it does before anything
 *   else there
 * @property {boolean} withoutFiles whether the run, which cannot bring the files of that turn back, can go back to it
 *   without them
 */

/** @type {import('./shape.js').Parse<Drift>} */
export const drift = (value, path) => {
  const raw = record(value, path);
  return {
    target: nullable(text)(raw.target ?? null, `${path}.target`),
    head: nullable(text)(raw.head ?? null, `${path}.head`),
    unpublished: flag(raw.unpublished ?? false, `${path}.unpublished`),
    goesBack: flag(raw.goes_back ?? false, `${path}.goes_back`),
    withoutFiles: flag(raw.without_files ?? false, `${path}.without_files`),
  };
};

/**
 * How a run went apart from its pull request; `null` when it did not, or nobody said so.
 * @param {Pick<import('./kanban-item.js').Item, 'runs'> | null} item
 * @param {string} key the run
 */
export const driftOf = (item, key) => item?.runs.find(({ run }) => run === key)?.drift ?? null;
