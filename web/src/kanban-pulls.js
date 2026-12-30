// @ts-check
/**
 * What a card says of the pull requests of its item. Pure.
 */

import { pullNamed, shortNameOf } from './kanban-pull-names.js';
import { pullRequest } from './kanban-references.js';
import { oneOf, record } from './shape.js';

/**
 * A pull request of an item with the state last reported of it.
 * @typedef {object} Pull
 * @property {import('./kanban-references.js').Named} pr
 * @property {'open' | 'merged' | 'closed'} state
 */

/** @type {readonly Pull['state'][]} */
const STATES = ['open', 'merged', 'closed'];

/** @type {import('./shape.js').Parse<Pull>} */
export const pull = (value, path) => {
  const raw = record(value, path);
  return { pr: pullRequest(raw.pr, `${path}.pr`), state: oneOf(STATES)(raw.state, `${path}.state`) };
};

/**
 * Whether a pull request is the one a name means. A full name tells it from every other; a number alone is
 * enough while nobody said of which repository.
 * @param {Pull} pull
 * @param {import('./kanban-pull-names.js').PullName} meant
 * @returns {boolean}
 */
export function isMeant({ pr }, meant) {
  const its = pullNamed(pr.title);
  return its?.number === meant.number && (meant.path === null || its.path?.toLowerCase() === meant.path.toLowerCase());
}

/**
 * What a card says of them: the first by its number alone, with the words that a reader hears around it,
 * and in full those that a number of how many more there are stands for.
 * @typedef {object} PullWords
 * @property {import('./kanban-references.js').Link} link where the first one leads
 * @property {string} repository the words before its number
 * @property {string} number such as `#57`
 * @property {string} state
 * @property {readonly string[]} others such as `acme/widgets#58, open`
 */

/**
 * @param {readonly Pull[]} pulls the one the work stands in first
 * @returns {PullWords | null} `null` for an item without a pull request
 */
export function pullWords([first, ...others]) {
  if (first === undefined) {
    return null;
  }
  const { title, main } = first.pr;
  const number = shortNameOf(title);
  return {
    link: main,
    repository: title.slice(0, -number.length),
    number,
    state: first.state,
    others: others.map(({ pr, state }) => `${pr.title}, ${state}`),
  };
}
