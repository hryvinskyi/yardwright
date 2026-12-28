// @ts-check
/**
 * What the form that changes how the runs of a machine work calls things, and what it says of the file
 * beside what a person typed. Pure.
 */

import { UNKNOWN_PROGRAM } from './machine-setup.js';
import { ROLES, profileOf, textOf } from './machine-setup-form.js';

/** @typedef {import('./machine-setup.js').SetAgent} SetAgent */
/** @typedef {import('./machine-setup.js').FileAgent} FileAgent */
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
 * Whether the file sets a time limit for an agent of its own, where it is otherwise for the one beside it.
 * @param {FileAgent} beside the agent as the person saw it, or the usual one where a profile leaves the role
 * @param {FileAgent | null} its
 */
const limitSaid = (beside, its) => (its === null || beside.isTimed === its.isTimed
  ? ''
  : `, ${its.isTimed ? 'with' : 'without'} a time limit, which only the file sets`);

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
 * @returns {ReadonlyMap<string, string>}
 */
export function fileSays({ standing: { setup, programs, pipelines }, typed, hasMoved }) {
  /** @param {string} place @param {import('./machine-setup-form.js').Role} role @param {FileAgent | null} mine @param {FileAgent | null} its @returns {Beside} */
  const agentBeside = (place, role, mine, its) => [place, mine, its, `${agentSaid(its, programs)}${limitSaid(mine ?? setup[role], its)}`];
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
