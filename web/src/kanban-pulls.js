// @ts-check
/**
 * What a card says of the pull requests of its item. Pure.
 */

import { pullNamed } from './kanban-pull-names.js';
import { pullRequest } from './kanban-references.js';
import { nullable, oneOf, record, text } from './shape.js';

/**
 * A pull request of an item with the state last reported of it.
 * @typedef {object} Pull
 * @property {import('./kanban-references.js').Named} pr
 * @property {'open' | 'merged' | 'closed'} state
 * @property {string | null} repositoryId the repository that holds it, by its id in the project's settings, such
 *   as `api`, which is not its path on the forge; `null` when none of the project's does, or nobody said
 */

/** @type {readonly Pull['state'][]} */
const STATES = ['open', 'merged', 'closed'];

/** @type {import('./shape.js').Parse<Pull>} */
export const pull = (value, path) => {
  const raw = record(value, path);
  return { pr: pullRequest(raw.pr, `${path}.pr`), state: oneOf(STATES)(raw.state, `${path}.state`), repositoryId: nullable(text)(raw.repository, `${path}.repository`) };
};

/**
 * The pull request a person means: by its name, and, where that has no path, on a machine that listens in the
 * repository of this id in the project's settings, `null` before one is chosen.
 * @typedef {import('./kanban-pull-names.js').PullName & { repositoryId: string | null }} Meant
 */

/**
 * Whether a pull request is the one meant. A full name tells it from every other; a number does so in one
 * repository, and is enough while it is not known in which.
 * @param {Pull} pull
 * @param {Meant} meant
 * @returns {boolean}
 */
export function isMeant({ pr, repositoryId }, meant) {
  const its = pullNamed(pr.title);
  if (its?.number !== meant.number) {
    return false;
  }
  return meant.path === null
    ? meant.repositoryId === null || repositoryId === null || meant.repositoryId === repositoryId
    : its.path?.toLowerCase() === meant.path.toLowerCase();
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
  const at = title.lastIndexOf('#');
  return {
    link: main,
    repository: title.slice(0, at),
    number: title.slice(at),
    state: first.state,
    others: others.map(({ pr, state }) => `${pr.title}, ${state}`),
  };
}
