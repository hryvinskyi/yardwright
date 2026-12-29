// @ts-check
/**
 * The session the agent of a run works in, parsed, and the words for how large it has grown: for the
 * member who runs it alone.
 */

import { compactText } from './amount-text.js';
import { agent } from './kanban-control.js';
import { ContractError, count, id, list, nullable, record, text } from './shape.js';

/**
 * A session: one talk of the agent of a run over its work.
 * @typedef {object} AgentSession
 * @property {import('./kanban-control.js').Agent} agent
 * @property {string | null} profile the one the agent was chosen by; `null` for the usual one of the machine
 * @property {{ used: number, window: number } | null} context how many tokens it takes, and how many its
 *   model holds; `null` while the agent's program does not tell
 * @property {number} shortened how many times the program made it shorter by itself
 */

/** @type {import('./shape.js').Parse<AgentSession & { number: number }>} */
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
  };
};

/** The one of a run's sessions that it works in. @type {import('./shape.js').Parse<AgentSession>} */
export const currentSession = (value, path) => {
  const raw = record(value, path);
  const current = id(raw.current, `${path}.current`);
  const found = list(session)(raw.list, `${path}.list`).find(({ number }) => number === current);
  if (found === undefined) {
    throw new ContractError(`${path}.current`, 'the number of a session in the list');
  }
  return found;
};

/** How much of its window a session takes. @param {NonNullable<AgentSession['context']>} context */
function shareWords({ used, window }) {
  const percent = Math.floor((used * 100) / window);
  return `${percent < 1 ? 'under 1' : percent}% of ${compactText(window)} tokens`;
}

/**
 * Whether the agent is not through with the first work it was given. Its program tells the size of a
 * session only at the end of a work.
 * @param {import('./kanban-runs.js').Standing} standing
 */
const isAtFirstWork = ({ state, round }) => (state === 'preparing' || state === 'implementing') && round <= 1;

/**
 * How large the session of a run is; `null` where there is nothing to say of it yet, or the machine told of
 * no session.
 * @param {Pick<import('./kanban-item.js').Run, 'agentSession' | 'standing'>} run
 * @returns {string | null}
 */
export function contextWords({ agentSession, standing }) {
  if (agentSession === null || (agentSession.context === null && isAtFirstWork(standing))) {
    return null;
  }
  const { context, shortened } = agentSession;
  const size = context === null ? 'not told by its program' : shareWords(context);
  return shortened === 0 ? size : `${size}, shortened ${shortened === 1 ? 'once' : `${shortened} times`}`;
}
