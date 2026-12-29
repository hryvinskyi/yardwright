// @ts-check
/**
 * The form that changes what the agents of a machine are given: what a person typed into it, beside what the
 * file of the machine says. Pure, so that what is asked of the machine is proven without a page.
 *
 * A server, a header and a variable keep their keys while others come and go, and an agent is known by its
 * profile and its role, so a place of the form names them by that: `servers.r2.headers.r1.variable`, or
 * `agents.quick/implementer.variables.r1.name`.
 *
 * An agent is given a server by the key of its row, whatever that is called: it keeps one that is renamed, and
 * loses one that is removed. Where only the file lists the servers, there are no rows, and it has their names.
 */

import { untouched, withLast } from './machine-rows.js';

/** @typedef {import('./machine-tools.js').Agent} Agent */
/** @typedef {import('./machine-tools.js').Place} Place */
/** @typedef {import('./machine-tools.js').Role} Role */
/** @typedef {import('./machine-tools.js').Server} Server */
/** @typedef {import('./machine-tools.js').Standing} Standing */
/** @typedef {import('./machine-tools.js').Variable} Variable */
/** @typedef {import('./machine-tools.js').ServerIs['kind']} Kind */

/** @typedef {import('./machine-rows.js').Row<import('./machine-tools.js').Header>} TypedHeader */

/**
 * The words of a server. Those of a program and of an address are both kept, so that a person can go back to
 * the other; only the ones of its kind are asked for. The arguments are the lines of one text.
 * @typedef {{ name: string, kind: Kind, command: string, arguments: string, url: string, headers: readonly TypedHeader[] }} ServerWords
 */

/** @typedef {import('./machine-rows.js').Row<ServerWords>} TypedServer */

/** @typedef {import('./machine-rows.js').Row<Variable>} TypedVariable */

/**
 * What an agent is to be given; `variables` are `null` where only the file changes them, and `given`, the
 * servers it gets, for one that reviews.
 * @typedef {{ key: string, profile: string | null, role: Role, variables: readonly TypedVariable[] | null, given: readonly string[] | null }} TypedAgent
 */

/**
 * What a person typed; `servers` are `null` where only the file changes them, and `gone` are the agents that
 * something was typed for before the file had them no more.
 * @typedef {{ servers: readonly TypedServer[] | null, agents: readonly TypedAgent[], gone: readonly Pick<Agent, 'profile' | 'role'>[] }} TypedTools
 */

/**
 * A form: what the agents were given when that was last read, and what is typed. `hasMoved`: it changed after
 * the person began, so they look their words over beside what the file says now.
 * @typedef {{ standing: Standing, typed: TypedTools, hasMoved: boolean }} ToolsForm
 */

/** @typedef {{ program: { command: string, arguments: readonly string[] } } | { address: { url: string, headers: readonly import('./machine-tools.js').Header[] } }} WantedIs */
/** @typedef {{ was: number | null, name: string, is: WantedIs }} WantedServer */
/** @typedef {{ was: number | null, name: string, value: string }} WantedVariable */
/** @typedef {{ agent: { profile?: string, role: Role }, environment: readonly WantedVariable[] | null, servers: readonly string[] | null }} WantedAgent */

/** What is asked of the machine, as the request writes it: `null` and an agent that is not there stay as they are. @typedef {{ servers: readonly WantedServer[] | null, agents: readonly WantedAgent[] }} WantedTools */

/** The text whose lines are these arguments. An empty last one is told by the line that ends before it. @param {readonly string[]} args */
export const argumentsText = (args) => (args.at(-1) === '' ? args.map((one) => `${one}\n`).join('') : args.join('\n'));

/** The arguments that a text says, one on each line. A new line at its end adds none. @param {string} text @returns {readonly string[]} */
export const argumentsIn = (text) => {
  const lines = text.split('\n');
  return lines.at(-1) === '' ? lines.slice(0, -1) : lines;
};

/** What names an agent in the form. @param {Pick<Agent, 'profile' | 'role'>} agent */
export const keyOf = ({ profile, role }) => `${profile ?? ''}/${role}`;

/** What the file says of an agent. @param {Standing} standing @param {string} key */
export const inFile = ({ agents }, key) => agents.find((agent) => keyOf(agent) === key) ?? null;

/** @type {ServerWords} */
const NO_WORDS = Object.freeze({ name: '', kind: 'program', command: '', arguments: '', url: '', headers: [] });

/** The words of a server of the file. @param {Server} server @returns {ServerWords} */
export const wordsOf = ({ name, is }) => (is.kind === 'program'
  ? { ...NO_WORDS, name, kind: 'program', command: is.command, arguments: argumentsText(is.arguments) }
  : { ...NO_WORDS, name, kind: 'address', url: is.url, headers: untouched(is.headers) });

/** The servers of the file, as rows into which nothing was typed. @param {Standing} standing */
export const serversIn = ({ servers }) => (servers === null ? null : untouched(servers.map(wordsOf)));

/**
 * The servers that an agent of the file has: their rows, or their names where only the file lists them.
 * @param {readonly TypedServer[] | null} rows with the places that the servers have in the file
 * @param {Standing} standing
 * @param {Agent} agent
 */
export const givenIn = (rows, standing, { servers }) => {
  if (servers === null || standing.servers === null) {
    return servers;
  }
  const names = standing.servers.map(({ name }) => name);
  return (rows ?? []).filter(({ was }) => was !== null && servers.includes(names[was] ?? '')).map(({ key }) => key);
};

/** An agent of the file, for whom nothing was typed. @param {readonly TypedServer[] | null} rows @param {Standing} standing @param {Agent} agent @returns {TypedAgent} */
export const agentIn = (rows, standing, agent) => ({
  key: keyOf(agent),
  profile: agent.profile,
  role: agent.role,
  variables: agent.variables === null ? null : untouched(agent.variables),
  given: givenIn(rows, standing, agent),
});

/** @param {Standing} standing @returns {ToolsForm} */
export const formOf = (standing) => {
  const servers = serversIn(standing);
  return { standing, typed: { servers, agents: standing.agents.map((agent) => agentIn(servers, standing, agent)), gone: [] }, hasMoved: false };
};

/** The rows with one of them changed. @template {{ key: string }} R @param {readonly R[]} rows @param {string} key @param {(row: R) => R} change */
const withChanged = (rows, key, change) => rows.map((row) => (row.key === key ? change(row) : row));

/** @param {TypedTools} typed @param {(rows: readonly TypedServer[]) => readonly TypedServer[]} change @returns {TypedTools} */
const inServers = (typed, change) => (typed.servers === null ? typed : { ...typed, servers: change(typed.servers) });

/** What was typed with an empty server more. @param {TypedTools} typed */
export const withServer = (typed) => inServers(typed, (rows) => withLast(rows, { ...NO_WORDS, was: null }));

/** What was typed without a server, which no agent is given then. @param {TypedTools} typed @param {string} key @returns {TypedTools} */
export const withoutServer = (typed, key) => ({
  ...inServers(typed, (rows) => rows.filter((row) => row.key !== key)),
  agents: typed.agents.map((agent) => ({ ...agent, given: agent.given?.filter((one) => one !== key) ?? null })),
});

/** What was typed with other words of a server. @param {TypedTools} typed @param {string} key @param {Partial<Omit<ServerWords, 'headers'>>} words */
export const withServerWords = (typed, key, words) => inServers(typed, (rows) => withChanged(rows, key, (row) => ({ ...row, ...words })));

/** @param {TypedTools} typed @param {string} key @param {(headers: readonly TypedHeader[]) => readonly TypedHeader[]} change */
const inHeaders = (typed, key, change) => inServers(typed, (rows) => withChanged(rows, key, (row) => ({ ...row, headers: change(row.headers) })));

/** What was typed with an empty header more at a server. @param {TypedTools} typed @param {string} key */
export const withHeader = (typed, key) => inHeaders(typed, key, (headers) => withLast(headers, { was: null, name: '', variable: '' }));

/** @param {TypedTools} typed @param {string} key @param {string} header */
export const withoutHeader = (typed, key, header) => inHeaders(typed, key, (headers) => headers.filter((one) => one.key !== header));

/** @param {TypedTools} typed @param {string} key @param {string} header @param {Partial<import('./machine-tools.js').Header>} words */
export const withHeaderWords = (typed, key, header, words) => inHeaders(typed, key, (headers) => withChanged(headers, header, (one) => ({ ...one, ...words })));

/** @param {TypedTools} typed @param {string} agent @param {(agent: TypedAgent) => TypedAgent} change @returns {TypedTools} */
const inAgent = (typed, agent, change) => ({ ...typed, agents: withChanged(typed.agents, agent, change) });

/** @param {TypedTools} typed @param {string} agent @param {(rows: readonly TypedVariable[]) => readonly TypedVariable[]} change */
const inVariables = (typed, agent, change) => inAgent(typed, agent, (one) => (one.variables === null ? one : { ...one, variables: change(one.variables) }));

/** What was typed with an empty variable more of an agent. @param {TypedTools} typed @param {string} agent */
export const withVariable = (typed, agent) => inVariables(typed, agent, (rows) => withLast(rows, { was: null, name: '', value: '' }));

/** @param {TypedTools} typed @param {string} agent @param {string} key */
export const withoutVariable = (typed, agent, key) => inVariables(typed, agent, (rows) => rows.filter((row) => row.key !== key));

/** @param {TypedTools} typed @param {string} agent @param {string} key @param {Partial<Variable>} words */
export const withVariableWords = (typed, agent, key, words) => inVariables(typed, agent, (rows) => withChanged(rows, key, (row) => ({ ...row, ...words })));

/** What was typed with an agent given a server, or not any more. @param {TypedTools} typed @param {string} agent @param {string} server @param {boolean} isGiven */
export const withGiven = (typed, agent, server, isGiven) => inAgent(typed, agent, (one) => {
  const others = one.given?.filter((key) => key !== server) ?? null;
  return { ...one, given: others !== null && isGiven ? [...others, server] : others };
});

/** How a server is reached, as the request writes it. @type {Readonly<Record<Kind, (words: ServerWords) => WantedIs>>} */
const IS = Object.freeze({
  program: ({ command, arguments: text }) => ({ program: { command, arguments: argumentsIn(text) } }),
  address: ({ url, headers }) => ({ address: { url, headers: headers.map(({ name, variable }) => ({ name, variable })) } }),
});

/** A server as it is asked for, without what is typed of the other kind. @param {ServerWords} words */
export const serverAsked = (words) => ({ name: words.name, is: IS[words.kind](words) });

/** @param {readonly TypedServer[]} rows @returns {readonly WantedServer[]} */
const serversAsked = (rows) => rows.map((row) => ({ was: row.was, ...serverAsked(row) }));

/** @param {readonly TypedVariable[]} rows @returns {readonly WantedVariable[]} */
const variablesAsked = (rows) => rows.map(({ was, name, value }) => ({ was, name, value }));

/** Whether rows say something else than the file, whose rows are `its`. @template R @param {readonly R[]} rows @param {readonly R[]} its */
const areOthers = (rows, its) => JSON.stringify(rows) !== JSON.stringify(its);

/** Whether the servers are others than the file says. @param {readonly TypedServer[] | null} rows @param {Standing} standing */
export const hasOtherServers = (rows, standing) => {
  const its = serversIn(standing);
  return rows !== null && (its === null || areOthers(serversAsked(rows), serversAsked(its)));
};

/** Whether the variables are others than an agent has in the file. @param {readonly TypedVariable[] | null} rows @param {readonly Variable[] | null} its */
export const hasOtherVariables = (rows, its) => rows !== null && (its === null || areOthers(variablesAsked(rows), variablesAsked(untouched(its))));

/** A server that an agent is given: its key in the form, its name as it is typed, and the one it has in the file. @typedef {{ id: string, name: string, itsName: string | null }} Named */

/** All servers there are for an agent to be given; none are known where only the file lists them. @param {Pick<ToolsForm, 'standing' | 'typed'>} form @returns {readonly Named[] | null} */
const allNamed = ({ standing, typed }) => (standing.servers === null
  ? null
  : typed.servers?.map(({ key, name, was }) => ({ id: key, name, itsName: was === null ? null : standing.servers?.[was]?.name ?? null })) ?? null);

/** The servers that are named so in the file alone. @param {readonly string[]} names @returns {readonly Named[]} */
const byName = (names) => names.map((name) => ({ id: name, name, itsName: name }));

/** What an agent is given, in the order of the servers. @param {Pick<ToolsForm, 'standing' | 'typed'>} form @param {TypedAgent} agent */
const givenTo = (form, { given }) => (given === null ? [] : (allNamed(form) ?? byName(given)).filter(({ id }) => given.includes(id)));

/**
 * Whether an agent is given other servers than the file gives it. A server of another name, or a new one of an
 * old name, is another: the machine gives an agent none only for being called so.
 * @param {Pick<ToolsForm, 'standing' | 'typed'>} form
 * @param {TypedAgent} agent
 */
export const isGivenOthers = (form, agent) => {
  const its = inFile(form.standing, agent.key)?.servers ?? null;
  const given = givenTo(form, agent);
  return its !== null && (given.length !== its.length || given.some(({ name, itsName }) => name !== itsName || !its.includes(name)));
};

/**
 * The servers a person can tick for an agent. Where its program takes none, or only the file lists the
 * servers, those are the ones it has: they can be taken from it, and no other given.
 * @param {ToolsForm} form
 * @param {string} key
 * @returns {readonly { id: string, name: string, isGiven: boolean }[]}
 */
export const ticksOf = (form, key) => {
  const agent = form.typed.agents.find((one) => one.key === key);
  const its = inFile(form.standing, key);
  const given = agent?.given ?? null;
  const has = its?.servers ?? null;
  if (its === null || given === null || has === null) {
    return [];
  }
  const all = allNamed(form);
  const offered = all === null || its.takesNoServers !== null
    ? (all ?? byName(has)).filter(({ id, itsName }) => given.includes(id) || (itsName !== null && has.includes(itsName)))
    : all;
  return offered.filter(({ name }) => name.trim() !== '').map(({ id, name }) => ({ id, name, isGiven: given.includes(id) }));
};

/** The agents that are to be given something else, each with what is asked for it. @param {ToolsForm} form @returns {readonly { agent: TypedAgent, wanted: WantedAgent }[]} */
const changedAgents = (form) => form.typed.agents.flatMap((agent) => {
  const { key, profile, role, variables } = agent;
  const its = inFile(form.standing, key);
  const hasVariables = its !== null && its.variables !== null && hasOtherVariables(variables, its.variables);
  const hasServers = isGivenOthers(form, agent);
  return hasVariables || hasServers ? [{
    agent,
    wanted: {
      agent: profile === null ? { role } : { profile, role },
      environment: hasVariables && variables !== null ? variablesAsked(variables) : null,
      servers: hasServers ? givenTo(form, agent).map(({ name }) => name) : null,
    },
  }] : [];
});

/** What is asked of the machine. @param {ToolsForm} form @returns {WantedTools} */
export const wantedOf = (form) => {
  const { standing, typed } = form;
  const isOther = standing.servers !== null && hasOtherServers(typed.servers, standing);
  return {
    servers: isOther && typed.servers !== null ? serversAsked(typed.servers) : null,
    agents: changedAgents(form).map(({ wanted }) => wanted),
  };
};

/** @param {ToolsForm} form */
export const asksNothing = (form) => {
  const { servers, agents } = wantedOf(form);
  return servers === null && agents.length === 0;
};

/**
 * The place, inside a server, of a field that the machine names.
 * @type {Readonly<Partial<Record<import('./machine-tools.js').Field, (server: TypedServer, item: number | null) => string>>>}
 */
const IN_SERVER = Object.freeze({
  was: () => 'name',
  name: () => 'name',
  command: () => 'command',
  argument: () => 'arguments',
  url: () => 'url',
  header: ({ headers }, item) => inList('headers', headers, item, 'name'),
  header_variable: ({ headers }, item) => inList('headers', headers, item, 'variable'),
});

/**
 * The same inside an agent.
 * @type {Readonly<Partial<Record<import('./machine-tools.js').Field, (agent: TypedAgent, item: number | null, given: readonly Named[]) => string>>>}
 */
const IN_AGENT = Object.freeze({
  was: ({ variables }, item) => inList('variables', variables, item, 'name'),
  variable: ({ variables }, item) => inList('variables', variables, item, 'name'),
  value: ({ variables }, item) => inList('variables', variables, item, 'value'),
  server: (_, item, given) => {
    const one = item === null ? undefined : given[item];
    return one === undefined ? 'servers' : `servers.${one.id}`;
  },
});

/** @param {string} list @param {readonly { key: string }[] | null} rows @param {number | null} item @param {string} field */
function inList(list, rows, item, field) {
  const row = item === null ? undefined : rows?.[item];
  return row === undefined ? list : `${list}.${row.key}.${field}`;
}

/**
 * The place in the form of what is named in the request that was made of it. An agent has its place there among
 * those that were sent.
 * @param {ToolsForm} form
 * @param {Place} place
 */
export const placeOf = (form, { part, row, field, item }) => {
  const at = row ?? -1;
  const [server, agent] = part === 'servers' ? [form.typed.servers?.[at], undefined] : [undefined, part === 'agents' ? changedAgents(form)[at]?.agent : undefined];
  if (server !== undefined) {
    const inside = field === null ? undefined : IN_SERVER[field];
    return `servers.${server.key}.${inside === undefined ? 'name' : inside(server, item)}`;
  }
  if (agent !== undefined) {
    const inside = field === null ? undefined : IN_AGENT[field];
    return ['agents', agent.key, ...(inside === undefined ? [] : [inside(agent, item, givenTo(form, agent))])].join('.');
  }
  return part;
};

/** The places inside a server that the form shows, by its kind. @type {Readonly<Record<Kind, (server: TypedServer) => readonly string[]>>} */
const SHOWN = Object.freeze({
  program: () => ['command', 'arguments'],
  address: ({ headers }) => ['url', 'headers', ...headers.flatMap(({ key }) => [`headers.${key}.name`, `headers.${key}.variable`])],
});

/** Whether the form shows a place, so that what is wrong there is said there. @param {ToolsForm} form @param {string} place */
export const isShown = (form, place) => [
  'servers',
  ...(form.typed.servers ?? []).flatMap((server) => ['name', ...SHOWN[server.kind](server)].map((one) => `servers.${server.key}.${one}`)),
  'agents',
  ...form.typed.agents.flatMap(({ key, variables }) => [
    '',
    '.variables',
    ...(variables ?? []).flatMap((row) => [`.variables.${row.key}.name`, `.variables.${row.key}.value`]),
    '.servers',
    ...ticksOf(form, key).map(({ id }) => `.servers.${id}`),
  ].map((one) => `agents.${key}${one}`)),
].includes(place);

/**
 * Whether the file starts to say what no older yw can read: such a yw refuses the whole file.
 * @param {ToolsForm} form
 */
export const isNewToOlder = ({ standing, typed }) => {
  const isBare = standing.servers?.length === 0 && standing.agents.every(({ variables, servers }) => variables?.length === 0 && (servers ?? []).length === 0);
  return isBare && ((typed.servers ?? []).length > 0 || typed.agents.some(({ variables }) => (variables ?? []).length > 0));
};
