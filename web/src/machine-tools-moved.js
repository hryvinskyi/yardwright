// @ts-check
/**
 * A form whose agents were given something else on the machine after the person began: what they typed is
 * brought together with what the file says now, and that is told beside it. Pure.
 */

import { NOTHING, NOT_SHOWN } from './machine-form-words.js';
import { rowsMoved, untouched } from './machine-rows.js';
import { goneSaid, serverSaid } from './machine-tools-words.js';
import { agentIn, givenIn, hasOtherServers, hasOtherVariables, inFile, isGivenOthers, keyOf, serverAsked, serversIn, wordsOf } from './machine-tools-form.js';

/** @typedef {import('./machine-tools.js').Agent} Agent */
/** @typedef {import('./machine-tools.js').Standing} Standing */
/** @typedef {import('./machine-tools.js').Variable} Variable */
/** @typedef {import('./machine-tools-form.js').ServerWords} ServerWords */
/** @typedef {import('./machine-tools-form.js').ToolsForm} ToolsForm */
/** @typedef {import('./machine-tools-form.js').TypedAgent} TypedAgent */
/** @typedef {import('./machine-tools-form.js').TypedServer} TypedServer */
/** @typedef {import('./machine-tools-form.js').TypedVariable} TypedVariable */

/** Whether two are called the same, which is how servers and variables are known again. @param {{ name: string }} one @param {{ name: string }} other */
const hasSameName = (one, other) => one.name === other.name;

/** @type {import('./machine-rows.js').Likeness<ServerWords>} */
const SERVERS = Object.freeze({
  knownBy: [hasSameName],
  isSame: (one, other) => JSON.stringify(serverAsked(one)) === JSON.stringify(serverAsked(other)),
  isAdded: hasSameName,
});

/** @type {import('./machine-rows.js').Likeness<Variable>} */
const VARIABLES = Object.freeze({
  knownBy: [hasSameName],
  isSame: (one, other) => hasSameName(one, other) && one.value === other.value,
  isAdded: hasSameName,
});

/** The rows in the order of the file, and the new ones after them. @template {{ was: number | null }} R @param {readonly R[]} rows */
const inOrder = (rows) => [...rows].sort((one, other) => (one.was ?? Number.MAX_SAFE_INTEGER) - (other.was ?? Number.MAX_SAFE_INTEGER));

/** The servers as the person has them now. A row stays the one it was, as agents are given it. @param {ToolsForm} form @param {Standing} now @returns {readonly TypedServer[] | null} */
const serversMoved = ({ standing: before, typed: { servers } }, now) => {
  if (servers === null || before.servers === null) {
    return serversIn(now);
  }
  if (now.servers === null) {
    return hasOtherServers(servers, before) ? servers : null;
  }
  return inOrder(rowsMoved(SERVERS, servers, before.servers.map(wordsOf), now.servers.map(wordsOf)));
};

/** @param {readonly TypedVariable[] | null} typed @param {readonly Variable[] | null} before @param {readonly Variable[] | null} now @returns {readonly TypedVariable[] | null} */
const variablesMoved = (typed, before, now) => {
  if (typed === null || before === null || !hasOtherVariables(typed, before)) {
    return now === null ? null : untouched(now);
  }
  return now === null ? typed : inOrder(rowsMoved(VARIABLES, typed, before, now));
};

/** The servers a person gave to an agent and took from it since the file was read. @param {ToolsForm} form @param {TypedAgent} agent */
const ticked = ({ standing, typed: { servers } }, { key, given }) => {
  const its = inFile(standing, key);
  const had = its === null ? [] : givenIn(servers, standing, its) ?? [];
  const has = given ?? [];
  return { added: has.filter((id) => !had.includes(id)), taken: had.filter((id) => !has.includes(id)) };
};

/**
 * What a server that was taken from an agent is known by now: where only the file lists the servers, before the
 * change or after it, that is the name it has there.
 * @param {ToolsForm} form
 * @param {readonly TypedServer[] | null} rows the servers as they are typed now
 * @param {Standing} now
 * @returns {(id: string) => string | undefined}
 */
const knownNow = ({ standing: before, typed }, rows, now) => (id) => {
  if ((before.servers === null) === (now.servers === null)) {
    return id;
  }
  if (now.servers === null) {
    return before.servers?.[typed.servers?.find(({ key }) => key === id)?.was ?? -1]?.name;
  }
  return rows?.find(({ was }) => was !== null && now.servers?.[was]?.name === id)?.key;
};

/** An agent of the file now, with what was typed for it. @param {ToolsForm} form @param {readonly TypedServer[] | null} rows @param {Standing} now @param {Agent} agent @returns {TypedAgent} */
const agentMoved = (form, rows, now, agent) => {
  const next = agentIn(rows, now, agent);
  const mine = form.typed.agents.find(({ key }) => key === next.key);
  if (mine === undefined) {
    return next;
  }
  const { added, taken } = ticked(form, mine);
  const without = taken.map(knownNow(form, rows, now));
  const its = next.given;
  const more = now.servers === null ? [] : added.filter((id) => !its?.includes(id) && rows?.some(({ key }) => key === id));
  return {
    ...next,
    variables: variablesMoved(mine.variables, inFile(form.standing, next.key)?.variables ?? null, agent.variables),
    given: its === null ? null : [...its.filter((id) => !without.includes(id)), ...more],
  };
};

/** Whether something was typed for an agent. @param {ToolsForm} form @param {TypedAgent} agent */
const isTyped = (form, agent) => {
  const { added, taken } = ticked(form, agent);
  return added.length > 0 || taken.length > 0 || hasOtherVariables(agent.variables, inFile(form.standing, agent.key)?.variables ?? null);
};

/**
 * What a person typed when the file changed after they began: theirs where they typed, and the file's own
 * everywhere else. What they typed for an agent that is there no more is gone with it.
 * @param {ToolsForm} form
 * @param {Standing} standing what the agents are given now
 * @returns {ToolsForm}
 */
export const movedTo = (form, standing) => {
  const { agents, gone } = form.typed;
  const servers = serversMoved(form, standing);
  const isGone = (/** @type {TypedAgent} */ { key }) => inFile(standing, key) === null;
  return {
    standing,
    hasMoved: true,
    typed: {
      servers,
      agents: standing.agents.map((agent) => agentMoved(form, servers, standing, agent)),
      gone: [
        ...gone.filter((agent) => inFile(standing, keyOf(agent)) === null),
        ...agents.filter((agent) => isGone(agent) && isTyped(form, agent)).map(({ profile, role }) => ({ profile, role })),
      ],
    },
  };
};

/** @param {readonly string[]} lines */
const said = (lines) => lines.join('\n') || NOTHING;

/** What the file says now of an agent for which something else is typed. @param {ToolsForm} form @param {TypedAgent} agent @returns {readonly [string, string][]} */
const agentSays = (form, agent) => {
  const its = inFile(form.standing, agent.key);
  const place = `agents.${agent.key}`;
  if (its === null) {
    return [];
  }
  return [
    ...(hasOtherVariables(agent.variables, its.variables)
      ? [/** @type {[string, string]} */ ([`${place}.variables`, its.variables === null ? NOT_SHOWN : said(its.variables.map(({ name, value }) => `${name}: ${value}`))])]
      : []),
    ...(isGivenOthers(form, agent) ? [/** @type {[string, string]} */ ([`${place}.servers`, its.servers?.join(', ') || NOTHING])] : []),
  ];
};

/**
 * What the file says now in each place where something else is typed; nothing while it is the one the person
 * began with.
 * @param {ToolsForm} form
 * @returns {ReadonlyMap<string, string>}
 */
export const fileSays = (form) => {
  const { standing, typed, hasMoved } = form;
  if (!hasMoved) {
    return new Map();
  }
  const servers = hasOtherServers(typed.servers, standing)
    ? [/** @type {[string, string]} */ (['servers', standing.servers === null ? NOT_SHOWN : said(standing.servers.map(serverSaid))])]
    : [];
  const gone = typed.gone.length === 0
    ? []
    : [/** @type {[string, string]} */ (['agents', [...new Set(typed.gone.map((agent) => goneSaid(agent, standing)))].join('\n')])];
  return new Map([...servers, ...gone, ...typed.agents.flatMap((agent) => agentSays(form, agent))]);
};
