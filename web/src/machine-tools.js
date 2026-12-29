// @ts-check
/**
 * What the agents of a machine are given beside their work, as the machine tells it to whoever has its code:
 * tool servers and environment variables. Parsed from what was opened. A value can be a password, so what is
 * said of an answer of another shape names the place alone. Pure.
 */

import { ROLES } from './machine-roles.js';
import { count, list, nullable, oneOf, oneWay, record, text } from './shape.js';

/** @typedef {import('./machine-roles.js').Role} Role */

/** A header that is sent to an address, with the whole value of a variable. @typedef {{ name: string, variable: string }} Header */

/**
 * How a tool server is reached: a program that is started for the agent, or an address.
 * @typedef {{ kind: 'program', command: string, arguments: readonly string[] } | { kind: 'address', url: string, headers: readonly Header[] }} ServerIs
 */

/** @typedef {{ name: string, is: ServerIs }} Server */

/** @typedef {{ name: string, value: string }} Variable */

/**
 * What an agent is given; `profile` is `null` for a usual one. `variables` are `null` where only the file
 * shows them, `servers` for an agent that reviews. Where its program takes none of the one or the other, that
 * has the name of the program.
 * @typedef {{
 *   profile: string | null,
 *   role: Role,
 *   variables: readonly Variable[] | null,
 *   servers: readonly string[] | null,
 *   takesNoVariables: string | null,
 *   takesNoServers: string | null,
 * }} Agent
 */

/**
 * What the agents are given, with what tells whether that is still so, and the changes the machine made last,
 * by the key that the page gave to each. `servers` are `null` where only the file shows them.
 * @typedef {{ servers: readonly Server[] | null, agents: readonly Agent[], digest: string, made: readonly string[] }} Standing
 */

const PARTS = Object.freeze(/** @type {const} */ (['form', 'servers', 'agents']));
const FIELDS = Object.freeze(/** @type {const} */ ([
  'was', 'name', 'command', 'argument', 'url', 'header', 'header_variable', 'variable', 'value', 'server',
]));
const FAULTS = Object.freeze(/** @type {const} */ ([
  'empty', 'long', 'character', 'twice', 'many', 'large', 'reserved', 'two_underscores', 'expands', 'home_directory', 'no_address',
  'sign_in', 'no_server', 'not_for_reviewer', 'not_taken', 'no_agent', 'was', 'in_file',
]));

/** @typedef {(typeof PARTS)[number]} Part */
/** @typedef {(typeof FIELDS)[number]} Field */

/** The rule that something breaks. @typedef {(typeof FAULTS)[number]} Fault */

/**
 * Where in a request something is: the server or the agent in its list, from 0; the field of it; and which
 * argument, header, variable or server of an agent, from 0. What has no need of one has `null`.
 * @typedef {{ part: Part, row: number | null, field: Field | null, item: number | null }} Place
 */

const WHYS = Object.freeze(/** @type {const} */ (['holds_variable', 'holds_server', 'led_by_an_older_yw']));

/**
 * Why a run would not end as it should after a change: it holds a variable that the change takes away, or empties while
 * a header is sent with it; it sends a header to a tool server whose address or headers the change takes away; or an
 * older yw leads it.
 * @typedef {(typeof WHYS)[number]} WhyInTheWay
 */

/** @typedef {{ run: string, why: WhyInTheWay }} RunInTheWay */

/**
 * Why the machine changed nothing: the agents are given something else by now; something cannot be so; runs are
 * in the way; the file is a link; or it could not be written.
 * @typedef {{ is: 'changed', standing: Standing }
 *   | { is: 'field', place: Place, why: Fault }
 *   | { is: 'runs_at_work', runs: readonly RunInTheWay[] }
 *   | { is: 'linked' | 'not_written' }} Refusal
 */

/** Why the machine has nothing to show: no settings of runs, or some that cannot be used or shown; or it did not know what was asked. @typedef {'no_file' | 'unusable' | 'not_understood'} NotShown */

/** @typedef {{ kind: 'stands', standing: Standing } | { kind: 'closed', why: NotShown } | { kind: 'refused', refusal: Refusal }} ToolsAnswer */

/** @type {import('./shape.js').Parse<Header>} */
const header = (value, path) => {
  const raw = record(value, path);
  return { name: text(raw.name, `${path}.name`), variable: text(raw.variable, `${path}.variable`) };
};

/** @type {import('./shape.js').Parse<ServerIs>} */
const serverIs = oneWay(/** @type {Record<ServerIs['kind'], (rest: unknown, path: string) => ServerIs>} */ ({
  program: (rest, path) => {
    const raw = record(rest, path);
    return { kind: 'program', command: text(raw.command, `${path}.command`), arguments: list(text)(raw.arguments, `${path}.arguments`) };
  },
  address: (rest, path) => {
    const raw = record(rest, path);
    return { kind: 'address', url: text(raw.url, `${path}.url`), headers: list(header)(raw.headers, `${path}.headers`) };
  },
}));

/** @type {import('./shape.js').Parse<Server>} */
const server = (value, path) => {
  const raw = record(value, path);
  return { name: text(raw.name, `${path}.name`), is: serverIs(raw.is, `${path}.is`) };
};

/** @type {import('./shape.js').Parse<Variable>} */
const variable = (value, path) => {
  const raw = record(value, path);
  return { name: text(raw.name, `${path}.name`), value: text(raw.value, `${path}.value`) };
};

/** What stands in a list; `null` where only the file shows it. @template T @param {import('./shape.js').Parse<T>} each @returns {import('./shape.js').Parse<readonly T[] | null>} */
const rowsOf = (each) => oneWay(/** @type {Record<string, (rest: unknown, path: string) => readonly T[] | null>} */ ({
  rows: list(each),
  in_file: () => null,
}));

/** @type {import('./shape.js').Parse<Agent>} */
const agent = (value, path) => {
  const raw = record(value, path);
  const is = record(raw.agent, `${path}.agent`);
  return {
    profile: nullable(text)(is.profile, `${path}.agent.profile`),
    role: oneOf(ROLES)(is.role, `${path}.agent.role`),
    variables: rowsOf(variable)(raw.environment, `${path}.environment`),
    servers: nullable(list(text))(raw.servers, `${path}.servers`),
    takesNoVariables: nullable(text)(raw.takes_no_variables, `${path}.takes_no_variables`),
    takesNoServers: nullable(text)(raw.takes_no_servers, `${path}.takes_no_servers`),
  };
};

/** @type {import('./shape.js').Parse<Standing>} */
const standing = (value, path) => {
  const raw = record(value, path);
  return {
    servers: rowsOf(server)(raw.servers, `${path}.servers`),
    agents: list(agent)(raw.agents, `${path}.agents`),
    digest: text(raw.digest, `${path}.digest`),
    made: list(text)(raw.made, `${path}.made`),
  };
};

/** @type {import('./shape.js').Parse<Place>} */
const place = (value, path) => {
  const raw = record(value, path);
  return {
    part: oneOf(PARTS)(raw.part, `${path}.part`),
    row: nullable(count)(raw.row, `${path}.row`),
    field: nullable(oneOf(FIELDS))(raw.field, `${path}.field`),
    item: nullable(count)(raw.item, `${path}.item`),
  };
};

/** @type {import('./shape.js').Parse<RunInTheWay>} */
const inTheWay = (value, path) => {
  const raw = record(value, path);
  return { run: text(raw.run, `${path}.run`), why: oneOf(WHYS)(raw.why, `${path}.why`) };
};

/** @type {import('./shape.js').Parse<Refusal>} */
const refusal = oneWay(/** @type {Record<Refusal['is'], (rest: unknown, path: string) => Refusal>} */ ({
  changed: (rest, path) => ({ is: 'changed', standing: standing(rest, path) }),
  field: (rest, path) => {
    const raw = record(rest, path);
    return { is: 'field', place: place(raw.place, `${path}.place`), why: oneOf(FAULTS)(raw.why, `${path}.why`) };
  },
  runs_at_work: (rest, path) => ({ is: 'runs_at_work', runs: list(inTheWay)(record(rest, path).runs, `${path}.runs`) }),
  linked: () => ({ is: 'linked' }),
  not_written: () => ({ is: 'not_written' }),
}));

/** @type {import('./shape.js').Parse<ToolsAnswer>} */
const aboutTools = oneWay(/** @type {Record<ToolsAnswer['kind'], (rest: unknown, path: string) => ToolsAnswer>} */ ({
  stands: (rest, path) => ({ kind: 'stands', standing: standing(rest, path) }),
  closed: (rest, path) => ({ kind: 'closed', why: oneOf(/** @type {const} */ (['no_file', 'unusable']))(rest, path) }),
  refused: (rest, path) => ({ kind: 'refused', refusal: refusal(rest, path) }),
}));

/** @type {import('./shape.js').Parse<ToolsAnswer>} */
const answer = oneWay(/** @type {Record<string, (rest: unknown, path: string) => ToolsAnswer>} */ ({
  tools: aboutTools,
  not_understood: () => ({ kind: 'closed', why: 'not_understood' }),
}));

/**
 * What the machine answered under its seal.
 * @param {unknown} opened the parsed JSON
 * @returns {ToolsAnswer}
 * @throws {import('./shape.js').ContractError} when the answer is not of that shape
 */
export const parseToolsAnswer = (opened) => answer(opened, '$');
