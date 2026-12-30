// @ts-check
/**
 * The sessions the agent of a run worked in, parsed, with the names their member gave them, and the words
 * for how large one has grown: for the member who runs it alone.
 */

import { compactText } from './amount-text.js';
import { agent } from './kanban-control.js';
import { ContractError, count, id, instant, list, nullable, record, text } from './shape.js';
import { tr, trCount } from './translate.js';

/**
 * A session: one talk of the agent of a run over its work.
 * @typedef {object} AgentSession
 * @property {number} number its place among the sessions of the run, from 1
 * @property {import('./kanban-control.js').Agent} agent
 * @property {string | null} profile the one the agent was chosen by; `null` for the usual one of the machine
 * @property {{ used: number, window: number } | null} context how many tokens it takes, and how many its
 *   model holds; `null` while the agent's program does not tell
 * @property {number} shortened how many times the program made it shorter by itself
 * @property {Date} beganAt
 */

/** @type {import('./shape.js').Parse<AgentSession>} */
const session = (value, path) => {
  const raw = record(value, path);
  return {
    number: id(raw.number, `${path}.number`),
    agent: agent(raw, path),
    profile: nullable(text)(raw.agents, `${path}.agents`),
    context: nullable((context, at) => {
      const { used, window } = record(context, at);
      return { used: count(used, `${at}.used`), window: id(window, `${at}.window`) };
    })(raw.context, `${path}.context`),
    shortened: nullable(count)(raw.shortened, `${path}.shortened`) ?? 0,
    beganAt: instant(raw.began_at, `${path}.began_at`),
  };
};

/** All sessions of a run. @type {import('./shape.js').Parse<AgentSession[]>} */
export const runSessions = (value, path) => list(session)(record(value, path).list, `${path}.list`);

/** The one of a run's sessions that it works in. @type {import('./shape.js').Parse<AgentSession>} */
export const currentSession = (value, path) => {
  const current = id(record(value, path).current, `${path}.current`);
  const found = runSessions(value, path).find(({ number }) => number === current);
  if (found === undefined) {
    throw new ContractError(`${path}.current`, 'the number of a session in the list');
  }
  return found;
};

/**
 * What the member of a run calls its sessions, by their numbers. A key that is no number of a session names
 * none.
 * @type {import('./shape.js').Parse<ReadonlyMap<number, string>>}
 */
export const sessionNames = (value, path) => new Map(Object.entries(record(value, path))
  .filter(([number]) => /^[1-9]\d*$/.test(number))
  .map(([number, name]) => [Number(number), text(name, `${path}.${number}`)]));

/** How much of its window a session takes. @param {NonNullable<AgentSession['context']>} context */
function shareWords({ used, window }) {
  const percent = Math.floor((used * 100) / window);
  const size = compactText(window);
  return percent < 1 ? tr('under 1% of {size} tokens', { size }) : tr('{percent}% of {size} tokens', { percent, size });
}

/**
 * Whether the agent is not through with the first work it was given. Its program tells the size of a
 * session only at the end of a work.
 * @param {import('./kanban-runs.js').Standing} standing
 */
const isAtFirstWork = ({ state, round }) => (state === 'preparing' || state === 'implementing') && round <= 1;

/**
 * How large a session of a run is; `null` where there is nothing to say of it yet, or the machine told of
 * no session. One that the agent is not in is through with its work.
 * @param {Pick<import('./kanban-item.js').Run, 'agentSession' | 'standing'>} run
 * @param {AgentSession | null} [of] the one it works in, where none is given
 * @returns {string | null}
 */
export function contextWords({ agentSession, standing }, of = agentSession) {
  if (of === null || (of.context === null && of.number === agentSession?.number && isAtFirstWork(standing))) {
    return null;
  }
  const { context, shortened } = of;
  const size = context === null ? tr('not told by its program') : shareWords(context);
  return shortened === 0 ? size : trCount('{size}, shortened once', '{size}, shortened {count} times', shortened, { size });
}
