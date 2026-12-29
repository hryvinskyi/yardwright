// @ts-check
/**
 * What the form that changes how the runs of a machine work calls things, and what it says of the file
 * beside what a person typed. Pure.
 */

import { ROLES } from './machine-roles.js';
import { UNKNOWN_PROGRAM } from './machine-setup.js';
import { inFile, originOfRest, profileOf, textOf } from './machine-setup-form.js';

/** @typedef {import('./machine-setup.js').SetAgent} SetAgent */
/** @typedef {import('./machine-setup.js').AgentRest} AgentRest */
/** @typedef {import('./machine-setup.js').FileAgent} FileAgent */
/** @typedef {import('./machine-setup.js').Setup} Setup */
/** @typedef {import('./machine-roles.js').Role} Role */
/** @typedef {import('./machine-setup-form.js').TypedProfile} TypedProfile */
/** @typedef {import('./machine-setup.js').Base} Base */
/** @typedef {import('./machine-setup.js').Program} Program */

/** What each template is called. @type {Readonly<Record<import('./machine-setup.js').Template, string>>} */
export const TEMPLATES = Object.freeze({ none: 'None', repository: 'The repository’s own', own: 'Mine' });

/** What a program is called that the file names and yw does not know there. */
export const UNKNOWN = 'A program yw does not know there';

/** @param {string} id @param {readonly Program[]} programs */
const programNamed = (id, programs) => (id === UNKNOWN_PROGRAM ? UNKNOWN : programs.find((one) => one.id === id)?.name ?? id);

/** An agent in the words of a person. @param {SetAgent | null} agent @param {readonly Program[]} programs @returns {string} */
export const agentSaid = (agent, programs) => {
  const said = agent === null ? [] : [agent.program === '' ? '' : programNamed(agent.program, programs), agent.model, agent.effort].filter((word) => word !== '');
  return said.length === 0 ? 'nothing named' : said.join(' · ');
};

/**
 * Where it is set what the agents of a machine are given beside their work.
 * @param {boolean} hasTools whether the page has a form for that: its button is named then, and else the file
 */
const toolsAt = (hasTools) => (hasTools ? '“Agent tools…”' : '.git/yw/run.toml on that machine');

/** What agents are given beside their work, as far as one of these has it; `null` for nothing. @param {readonly Pick<AgentRest, 'hasVariables' | 'hasServers'>[]} agents */
function givenTo(agents) {
  const variables = agents.some(({ hasVariables }) => hasVariables) ? ['variables'] : [];
  const servers = agents.some(({ hasServers }) => hasServers) ? ['tool servers'] : [];
  const given = [...variables, ...servers];
  return given.length === 0 ? null : given.join(' and ');
}

/** That an agent of the file keeps what it is given beside its work; `null` where that is nothing. @param {FileAgent} agent @param {boolean} hasTools */
export const staySaid = (agent, hasTools) => {
  const given = givenTo([agent]);
  return given === null ? null : `Its ${given} are set in ${toolsAt(hasTools)} and stay.`;
};

/**
 * What becomes of the variables and tool servers that the file gives the agent of a role; `null` where there
 * are none.
 * @param {TypedProfile} profile
 * @param {Role} role
 * @param {Setup} setup
 * @param {boolean} hasTools
 */
export function toolsSaid(profile, role, setup, hasTools) {
  if (profile[role] === null) {
    const set = inFile(profile, role, setup);
    const lost = givenTo(set === null ? [] : [set]);
    return lost === null ? null : `The ${lost} that ${toolsAt(hasTools)} sets for it here are not kept.`;
  }
  const { whose, agent } = originOfRest(profile, role, setup);
  const given = givenTo([agent]);
  if (given === null || whose === 'its') {
    return staySaid(agent, hasTools);
  }
  return `It gets the ${given} that ${toolsAt(hasTools)} sets for the usual one, if its program takes them.`;
}

/**
 * Which profiles of the file nothing is made of any more, so that what their agents are given goes with them.
 * @param {Pick<import('./machine-setup-form.js').Typed, 'profiles'>} typed
 * @param {Setup} setup
 * @param {boolean} hasTools
 * @returns {readonly string[]}
 */
export const goneSaid = ({ profiles }, setup, hasTools) => setup.profiles.flatMap((there) => {
  const given = givenTo(ROLES.flatMap((role) => there[role] ?? []));
  return given === null || profiles.some(({ was }) => was === there.name)
    ? []
    : [`Saving deletes the profile ${there.name} with the ${given} that ${toolsAt(hasTools)} sets for it.`];
});

/**
 * What the file sets for an agent and this form does not change, where it is otherwise for the one beside it.
 * @param {FileAgent} beside the agent as the person saw it, or the usual one where a profile leaves the role
 * @param {FileAgent | null} its
 * @param {boolean} hasTools
 */
const restSaid = (beside, its, hasTools) => (its === null ? '' : [
  { was: beside.isTimed, is: its.isTimed, what: 'a time limit, which only the file sets' },
  { was: beside.hasVariables, is: its.hasVariables, what: `variables, which ${toolsAt(hasTools)} sets` },
  { was: beside.hasServers, is: its.hasServers, what: `tool servers, which ${toolsAt(hasTools)} sets` },
].filter(({ was, is }) => was !== is).map(({ is, what }) => `, ${is ? 'with' : 'without'} ${what}`).join(''));

/** What the file says of the base, and where that lies if the person saw it elsewhere. @param {Base} mine @param {Base} its */
function baseSaid(mine, its) {
  if (its.kind !== 'branch') {
    return 'something that only the file can change';
  }
  return mine.kind === 'branch' && mine.remote === its.remote
    ? its.branch
    : `${its.branch} on ${its.remote === null ? 'no remote' : `the remote ${its.remote}`}, which only the file changes`;
}

/** A place of the form: what is typed there, what the file says there, and that in the words of a person. @typedef {[place: string, mine: unknown, its: unknown, said: string]} Beside */

/**
 * What the file says now where the person typed something else, by the place it is said at; nothing
 * while the file is the one they began with.
 * @param {import('./machine-setup-form.js').SetupForm} form
 * @param {boolean} hasTools whether the page has a form for what the agents of that machine are given
 * @returns {ReadonlyMap<string, string>}
 */
export function fileSays({ standing: { setup, programs, pipelines }, typed, hasMoved }, hasTools) {
  /** @param {string} place @param {Role} role @param {FileAgent | null} mine @param {FileAgent | null} its @returns {Beside} */
  const agentBeside = (place, role, mine, its) => [place, mine, its, `${agentSaid(its, programs)}${restSaid(mine ?? setup[role], its, hasTools)}`];
  /** @type {Beside[]} */
  const places = [
    ...ROLES.map((role) => agentBeside(role, role, typed[role], setup[role])),
    ...typed.profiles.flatMap((profile) => {
      const its = profileOf(profile.was ?? profile.name, setup);
      return its === null ? [] : ROLES.map((role) => agentBeside(`${profile.key}.${role}`, role, profile[role], its[role]));
    }),
    ['pipeline', typed.pipeline, setup.pipeline, pipelines.find(({ name }) => name === setup.pipeline)?.title ?? setup.pipeline ?? 'nothing yw can use'],
    ['base', typed.base, setup.base, baseSaid(typed.base, setup.base)],
    ['branch_prefix', typed.prefix, setup.prefix, setup.prefix === '' ? 'nothing, so your handle' : setup.prefix],
    ['pull_request.describe', typed.describes, setup.describes, setup.describes ? 'on' : 'off'],
    ['pull_request.draft', typed.drafts, setup.drafts, setup.drafts ? 'on' : 'off'],
    ['pull_request.template', typed.template, setup.template, TEMPLATES[setup.template]],
    ...(typed.template === 'own' ? [/** @type {Beside} */ (['pull_request.own_template', typed.own, textOf(setup.own), setup.own ?? 'something yw cannot read'])] : []),
  ];
  return new Map(places.flatMap(([place, mine, its, said]) => (hasMoved && JSON.stringify(mine) !== JSON.stringify(its) ? [[place, said]] : [])));
}
