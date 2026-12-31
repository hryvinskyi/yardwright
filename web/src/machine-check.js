// @ts-check
/** What a machine finds when it looks itself over, as it tells whoever has the code of its terminal. */

import { count, list, nullable, oneOf, oneWay, record, text } from './shape.js';

/**
 * How a part stands: as a run needs it; not so, which stops a run; not there, which a run can do without; or
 * only a run shows it.
 * @typedef {'fit' | 'amiss' | 'absent' | 'unseen'} PartStanding
 */

/** A part that says no more of itself than which it is. @typedef {'sign_in' | 'hooks' | 'settings' | 'forge_sign_in' | 'agents_at_work' | 'pool'} PlainPart */

/**
 * What was looked at: one of the parts every machine has; a program that every run needs; an agent; the
 * checks of the settings; or something that is there for agents beside a run.
 * @typedef {{ part: PlainPart }
 *   | { part: 'program', name: string }
 *   | { part: 'agent', role: import('./machine-roles.js').Role, profile: string | null, program: string | null }
 *   | { part: 'checks', count: number }
 *   | { part: 'installed', what: string }} Part
 */

/** A part as it was found; `why` is what a run that it stops says, in the machine's own words. @typedef {Part & { standing: PartStanding, why: string | null }} CheckedPart */

/** @typedef {{ kind: 'found', parts: readonly CheckedPart[] } | { kind: 'closed', why: 'not_understood' }} CheckAnswer */

/** @type {readonly CheckedPart['part'][]} */
const PARTS = ['sign_in', 'hooks', 'settings', 'forge_sign_in', 'agents_at_work', 'pool', 'program', 'agent', 'checks', 'installed'];

/** @type {readonly PartStanding[]} */
const STANDINGS = ['fit', 'amiss', 'absent', 'unseen'];

/** @param {Record<string, unknown>} raw @param {string} path @returns {Part} */
const partOf = (raw, path) => {
  const part = oneOf(PARTS)(raw.part, `${path}.part`);
  switch (part) {
    case 'program':
      return { part, name: text(raw.name, `${path}.name`) };
    case 'agent': {
      const agent = record(raw.agent, `${path}.agent`);
      return {
        part,
        role: oneOf(/** @type {const} */ (['implementer', 'reviewer']))(agent.role, `${path}.agent.role`),
        profile: nullable(text)(agent.profile, `${path}.agent.profile`),
        program: nullable(text)(raw.program, `${path}.program`),
      };
    }
    case 'checks':
      return { part, count: count(raw.count, `${path}.count`) };
    case 'installed':
      return { part, what: text(raw.what, `${path}.what`) };
    default:
      return { part };
  }
};

/** @type {import('./shape.js').Parse<CheckedPart>} */
const checkedPart = (value, path) => {
  const raw = record(value, path);
  return {
    ...partOf(raw, path),
    standing: oneOf(STANDINGS)(raw.standing, `${path}.standing`),
    why: nullable(text)(raw.why, `${path}.why`),
  };
};

/** @type {import('./shape.js').Parse<CheckAnswer>} */
const answer = oneWay(/** @type {Record<string, (rest: unknown, path: string) => CheckAnswer>} */ ({
  check: (rest, path) => ({ kind: 'found', parts: list(checkedPart)(record(rest, path).parts, `${path}.parts`) }),
  not_understood: () => ({ kind: 'closed', why: 'not_understood' }),
}));

/**
 * What the machine answered under its seal.
 * @param {unknown} opened the parsed JSON
 * @returns {CheckAnswer}
 * @throws {import('./shape.js').ContractError} when the answer is not of that shape
 */
export const parseCheckAnswer = (opened) => answer(opened, '$');
