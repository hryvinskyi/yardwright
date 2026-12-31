// @ts-check
/**
 * What a run was started with, as its machine or the request for it said it, parsed. Pure.
 */

import { nullable, oneOf, oneWay, record, text } from './shape.js';

/**
 * What a run was started with. `null` stands for what its machine was left to decide, and for a run that
 * began from its base. In a pull request a run went on, on the branch that was there, or it began `beside` it with
 * a branch of its own.
 * @typedef {object} Began
 * @property {string | null} base
 * @property {string | null} profile
 * @property {{ kind: 'pull', pr: string, way: 'go_on' | 'beside' } | { kind: 'run', run: string } | null} from `pr` is
 *   the full name of the pull request
 */

const WAYS = Object.freeze(/** @type {const} */ (['go_on', 'beside']));

/** @type {import('./shape.js').Parse<Began['from']>} */
const from = oneWay(/** @type {Readonly<Record<string, import('./shape.js').Parse<NonNullable<Began['from']>>>>} */ ({
  pull: (value, path) => {
    const raw = record(value, path);
    return { kind: 'pull', pr: text(raw.pr, `${path}.pr`), way: oneOf(WAYS)(raw.way, `${path}.way`) };
  },
  run: (value, path) => ({ kind: 'run', run: text(value, path) }),
}));

/** @type {import('./shape.js').Parse<Began>} */
export const beganWith = (value, path) => {
  const raw = record(value, path);
  return {
    base: nullable(text)(raw.base ?? null, `${path}.base`),
    profile: nullable(text)(raw.profile ?? null, `${path}.profile`),
    from: nullable(from)(raw.from ?? null, `${path}.from`),
  };
};

/**
 * What a start was asked for with. `null` stands for what its machine was left to decide.
 * @typedef {Began & { pipeline: string | null, branch: string | null, opens: 'draft' | 'ready' | null }} Asked
 */

const OPENS = Object.freeze(/** @type {const} */ (['draft', 'ready']));

/** @type {import('./shape.js').Parse<Asked>} */
export const askedWith = (value, path) => {
  const raw = record(value, path);
  return {
    ...beganWith(value, path),
    pipeline: nullable(text)(raw.pipeline, `${path}.pipeline`),
    branch: nullable(text)(raw.branch, `${path}.branch`),
    opens: nullable(oneOf(OPENS))(raw.opens, `${path}.opens`),
  };
};
