// @ts-check
/**
 * The form that changes how the runs of a machine work: what a person typed into it, beside what the
 * file of the machine says. Pure, so that what is asked of the machine is proven without a page.
 *
 * What a field is refused for comes back by its place, such as `profiles.0.reviewer.model`. A profile
 * keeps its key while others come and go, so a place of the form names it by that: `p3.reviewer.model`.
 */

import { ROLES } from './machine-roles.js';
import { UNKNOWN_PROGRAM } from './machine-setup.js';
import { tr } from './translate.js';

/** @typedef {import('./machine-setup.js').SetAgent} SetAgent */
/** @typedef {import('./machine-setup.js').AgentRest} AgentRest */
/** @typedef {import('./machine-setup.js').FileAgent} FileAgent */
/** @typedef {import('./machine-setup.js').Base} Base */
/** @typedef {import('./machine-setup.js').FileProfile} FileProfile */
/** @typedef {import('./machine-setup.js').Setup} Setup */
/** @typedef {import('./machine-setup.js').Standing} Standing */
/** @typedef {import('./machine-setup.js').Program} Program */

/** @typedef {import('./machine-roles.js').Role} Role */

/**
 * A profile as it is typed; `was` is the one of the file it is made of, `null` for a new one, and a role
 * that is `null` stays as it is without the profile.
 * @typedef {{ key: string, was: string | null, name: string, implementer: FileAgent | null, reviewer: FileAgent | null }} TypedProfile
 */

/**
 * What a person typed. What the file says is there as it says it, `null` where it cannot be used. What this
 * form does not change stands as the person saw it: the time limit, the variables and the tool servers of an
 * agent, and where the base lies.
 * @typedef {object} Typed
 * @property {FileAgent} implementer
 * @property {FileAgent} reviewer
 * @property {readonly TypedProfile[]} profiles
 * @property {string | null} pipeline
 * @property {Base} base
 * @property {string} prefix
 * @property {boolean} describes
 * @property {boolean} drafts
 * @property {import('./machine-setup.js').Template} template
 * @property {string | null} own
 */

/**
 * A form: how the file stood when it was last read, and what is typed. `hasMoved`: the file changed
 * after the person began, so they look their words over beside what it says now.
 * @typedef {{ standing: Standing, typed: Typed, hasMoved: boolean }} SetupForm
 */

/** An agent of which nothing is named. @type {Readonly<SetAgent>} */
const NOBODY = Object.freeze({ program: '', model: '', effort: '' });

/** @param {SetAgent} agent @returns {SetAgent} */
const words = ({ program, model, effort }) => ({ program, model, effort });

/** @param {AgentRest} agent @returns {AgentRest} */
export const restOf = ({ isTimed, hasVariables, hasServers }) => ({ isTimed, hasVariables, hasServers });

/** An agent, if there is one, without what else the file says of it. @param {SetAgent | null} agent */
const wordsOf = (agent) => (agent === null ? null : words(agent));

/** Whether two agents, or two that are not there, are named alike. @param {SetAgent | null} one @param {SetAgent | null} other */
export const isAlike = (one, other) => JSON.stringify(wordsOf(one)) === JSON.stringify(wordsOf(other));

/** The branch that work begins from; `null` where only the file can change it. @param {Base} base */
export const branchOf = (base) => (base.kind === 'branch' ? base.branch : null);

/** The profile the file has by that name. @param {string} name @param {Setup} setup */
export const profileOf = (name, { profiles }) => profiles.find((one) => one.name === name) ?? null;

/** A key that no profile of these has. @param {readonly TypedProfile[]} profiles */
const nextKey = (profiles) => `p${Math.max(0, ...profiles.map(({ key }) => Number(key.slice(1)))) + 1}`;

/**
 * The profiles with one more, last.
 * @param {readonly TypedProfile[]} profiles
 * @param {Omit<TypedProfile, 'key'>} profile
 * @param {readonly TypedProfile[]} [gone] profiles that are there no more, whose keys the new one does not get either
 * @returns {readonly TypedProfile[]}
 */
export const withOne = (profiles, profile, gone = []) => [...profiles, { key: nextKey([...profiles, ...gone]), ...profile }];

/** A profile of which nothing was typed. @param {FileProfile} profile @returns {Omit<TypedProfile, 'key'>} */
export const asInFile = ({ name, implementer, reviewer }) => ({ was: name, name, implementer, reviewer });

/**
 * A text of several lines as it is compared and sent. The machine leaves a byte order mark at its
 * beginning, and `trim` takes it away: both sides of a comparison have to be brought to this form.
 * @param {string | null} text
 */
export const textOf = (text) => text?.replaceAll('\r\n', '\n').trim() ?? null;

/** What a form says that nothing was typed into. @param {Setup} setup @returns {Typed} */
export const untouched = (setup) => ({
  implementer: setup.implementer,
  reviewer: setup.reviewer,
  profiles: setup.profiles.reduce((all, one) => withOne(all, asInFile(one)), /** @type {readonly TypedProfile[]} */ ([])),
  pipeline: setup.pipeline,
  base: setup.base,
  prefix: setup.prefix,
  describes: setup.describes,
  drafts: setup.drafts,
  template: setup.template,
  own: textOf(setup.own),
});

/** @param {Standing} standing @returns {SetupForm} */
export const formOf = (standing) => ({ standing, typed: untouched(standing.setup), hasMoved: false });

/**
 * What was typed with some fields changed. A template is filled by a description, so without one there
 * is none.
 * @param {Typed} typed
 * @param {Partial<Typed>} change
 * @returns {Typed}
 */
export const typedWith = (typed, change) => {
  const next = { ...typed, ...change };
  return next.describes ? next : { ...next, template: 'none' };
};

/** What was typed, with work that begins from another branch. @param {Typed} typed @param {string} branch @returns {Typed} */
export const withBranch = (typed, branch) => (typed.base.kind === 'branch' ? typedWith(typed, { base: { ...typed.base, branch } }) : typed);

/** @param {Typed} typed @param {string} key @param {Partial<Omit<TypedProfile, 'key'>>} change @returns {Typed} */
export const withProfile = (typed, key, change) => typedWith(typed, {
  profiles: typed.profiles.map((one) => (one.key === key ? { ...one, ...change } : one)),
});

/** What the file says of a role of the profile that this one is made of. @param {Pick<TypedProfile, 'was'>} profile @param {Role} role @param {Setup} setup @returns {FileAgent | null} */
export const inFile = ({ was }, role, setup) => (was === null ? null : profileOf(was, setup)?.[role] ?? null);

/**
 * The agent of the file that one of a profile has what this form does not change from: its own there, or,
 * once the profile begins to name the agent, the usual one.
 * @param {Pick<TypedProfile, 'was'>} profile
 * @param {Role} role
 * @param {Setup} setup
 * @returns {{ whose: 'its' | 'usual', agent: FileAgent }}
 */
export const originOfRest = (profile, role, setup) => {
  const set = inFile(profile, role, setup);
  return set === null ? { whose: 'usual', agent: setup[role] } : { whose: 'its', agent: set };
};

/**
 * An agent that a profile begins to name.
 * @param {Pick<TypedProfile, 'was'>} profile
 * @param {Role} role
 * @param {Setup} setup
 * @returns {FileAgent}
 */
export const begunAgent = (profile, role, setup) => ({ ...NOBODY, ...restOf(originOfRest(profile, role, setup).agent) });

/** A new profile, whose name the person gives it. @param {Typed} typed @param {Setup} setup @returns {Typed} */
export const withNewProfile = (typed, setup) => typedWith(typed, {
  profiles: withOne(typed.profiles, { was: null, name: '', implementer: begunAgent({ was: null }, 'implementer', setup), reviewer: null }),
});

/** A profile that is made of the one with `key`, with all that the file says of that one. @param {Typed} typed @param {string} key @returns {Typed} */
export const withCopyOf = (typed, key) => {
  const at = typed.profiles.findIndex((one) => one.key === key);
  const of = typed.profiles[at];
  return of === undefined
    ? typed
    : typedWith(typed, { profiles: [...typed.profiles.slice(0, at + 1), { ...of, key: nextKey(typed.profiles), name: '' }, ...typed.profiles.slice(at + 1)] });
};

/** @param {Typed} typed @param {string} key @returns {Typed} */
export const withoutProfile = (typed, key) => typedWith(typed, { profiles: typed.profiles.filter((one) => one.key !== key) });

/**
 * Whose time limit of the file an agent of a profile works by: its own, or, once the profile begins to
 * name the agent, that of the usual one; `null` for none.
 * @param {TypedProfile} profile
 * @param {Role} role
 * @param {Setup} setup
 * @returns {'its' | 'usual' | null}
 */
export const limitOf = (profile, role, setup) => {
  const { whose, agent } = originOfRest(profile, role, setup);
  return profile[role] !== null && agent.isTimed ? whose : null;
};

/** An agent without the blank space around its words. @param {FileAgent} agent @returns {FileAgent} */
const tidyAgent = (agent) => ({ ...agent, model: agent.model.trim() });

/**
 * What was typed without the blank space around the words, which the machine takes for nothing.
 * @param {Typed} typed
 * @returns {Typed}
 */
export const trimmed = (typed) => ({
  ...typed,
  implementer: tidyAgent(typed.implementer),
  reviewer: tidyAgent(typed.reviewer),
  profiles: typed.profiles.map((profile) => ({
    ...profile,
    name: profile.name.trim(),
    implementer: profile.implementer === null ? null : tidyAgent(profile.implementer),
    reviewer: profile.reviewer === null ? null : tidyAgent(profile.reviewer),
  })),
  base: typed.base.kind === 'branch' ? { ...typed.base, branch: typed.base.branch.trim() } : typed.base,
  prefix: typed.prefix.trim(),
  own: textOf(typed.own),
});

/** An empty word is none. @param {string} word */
const given = (word) => (word === '' ? null : word);

/** @param {SetAgent} agent */
const draftOf = ({ program, model, effort }) => ({ program: given(program), model: given(model), effort: given(effort) });

/** What a role of a profile is asked to be. @param {TypedProfile} profile @param {Role} role @param {Setup} setup */
const roleAsked = (profile, role, setup) => {
  const agent = profile[role];
  const set = inFile(profile, role, setup);
  if (agent === null) {
    return 'left';
  }
  return set !== null && isAlike(set, agent) ? 'kept' : { agent: draftOf(agent) };
};

/** What is asked of the machine, as the request writes it. @param {SetupForm} form */
export function wantedOf({ standing: { setup }, typed }) {
  const { implementer, reviewer, profiles, pipeline, base, prefix, describes, drafts, template, own } = trimmed(typed);
  const [branch, set] = [branchOf(base), branchOf(setup.base)];
  return {
    implementer: isAlike(setup.implementer, implementer) ? null : draftOf(implementer),
    reviewer: isAlike(setup.reviewer, reviewer) ? null : draftOf(reviewer),
    profiles: profiles.map((profile) => ({
      name: profile.name,
      was: profile.was,
      implementer: roleAsked(profile, 'implementer', setup),
      reviewer: roleAsked(profile, 'reviewer', setup),
    })),
    pipeline: pipeline === setup.pipeline ? null : pipeline,
    base: set === null || branch === set ? null : branch,
    branch_prefix: given(prefix),
    pull_request: { describe: describes, draft: drafts, template, own_template: template !== 'own' || own === textOf(setup.own) ? null : own },
  };
}

/** What a form asks for, in whatever order its profiles stand. @param {SetupForm} form */
const asked = (form) => {
  const { profiles, ...rest } = wantedOf(form);
  return JSON.stringify([rest, profiles.map((profile) => JSON.stringify(profile)).sort()]);
};

/**
 * Whether a form asks for nothing. Two profiles that change places are something, also where both say
 * the same: what only the file says of each goes with it.
 * @param {SetupForm} form
 */
export const asksNothing = (form) => asked(form) === asked(formOf(form.standing));

/** Why a form cannot be sent: the place of a field, and what is said there. @typedef {{ place: string, why: string }} Stop */

/**
 * The first agent that is to change while nobody here knows what it works in: the machine keeps the word
 * of its file only for one that stays as it is.
 * @param {SetupForm} form
 * @returns {Stop | null}
 */
export function stopOf({ standing: { setup }, typed: raw }) {
  const typed = trimmed(raw);
  const changed = [
    ...ROLES.map((role) => ({ place: role, agent: typed[role], set: /** @type {SetAgent | null} */ (setup[role]) })),
    ...typed.profiles.flatMap((profile) => ROLES.map((role) => ({ place: `${profile.key}.${role}`, agent: profile[role], set: inFile(profile, role, setup) }))),
  ];
  const lost = changed.find(({ agent, set }) => agent?.program === UNKNOWN_PROGRAM && !isAlike(agent, set));
  return lost === undefined
    ? null
    : { place: `${lost.place}.program`, why: tr('Choose the program: yw does not know the one that the file names, so it cannot be told anything new.') };
}

/** The place in the form of a field of the request that was made of it. @param {Typed} typed @param {string} field @returns {string} */
export const placeOf = ({ profiles }, field) => field.replace(/^profiles\.(\d+)/, (whole, index) => profiles[Number(index)]?.key ?? whole);

/**
 * The words of an agent's program, in their order, or, where that is not known, those that all the programs
 * have which the machine chooses among, in the order of the first.
 * @param {(program: Program) => readonly string[]} wordsIn
 * @returns {(programs: readonly Program[], named: string, usual?: string) => readonly string[]} `named` is the
 *   program of the agent, and `usual` the one that a profile leaves the role when it names none
 */
const sharedBy = (wordsIn) => (programs, named, usual = '') => {
  const id = named === '' ? usual : named;
  const isOpen = id === '' || id === UNKNOWN_PROGRAM;
  const [first = [], ...others] = programs.filter((one) => (isOpen ? !one.isExplicit : one.id === id)).map(wordsIn);
  return first.filter((word) => others.every((has) => has.includes(word)));
};

/** How much an agent can be told to reason, from the least. */
export const effortsOf = sharedBy(({ efforts }) => efforts);

/** The models to offer for an agent. It can be told any other as well. */
export const modelsOf = sharedBy(({ models }) => models);

/**
 * An agent told to work in another program: a model is one of its program, and so is how much it reasons
 * where the other cannot be told that.
 * @param {FileAgent} agent
 * @param {string} program
 * @param {readonly Program[]} programs
 * @param {string} [usual]
 * @returns {FileAgent}
 */
export const inProgram = (agent, program, programs, usual) => ({
  ...agent,
  program,
  model: '',
  effort: effortsOf(programs, program, usual).includes(agent.effort) ? agent.effort : '',
});

/**
 * What the file starts to say that no older yw can read: such a yw refuses the whole file.
 * @param {SetupForm} form
 */
export const isNewToOlder = ({ standing: { setup }, typed }) => (typed.prefix.trim() !== '' && setup.prefix === '') || (typed.template === 'own' && setup.template !== 'own');

/** The runs that would not go on, as their pull requests are described and the file is to describe none. @param {SetupForm} form */
export const leftWithout = ({ standing: { setup, described }, typed }) => (setup.describes && !typed.describes ? described : []);

/** The places of an agent of the form. @param {string} role @param {SetAgent | null} agent */
const agentPlaces = (role, agent) => (agent === null ? [] : [role, ...Object.keys(words(agent)).map((word) => `${role}.${word}`)]);

/** The places that a form shows, so that what is said of any other finds somewhere to be read. @param {Typed} typed @returns {readonly string[]} */
export const placesOf = (typed) => [
  ...ROLES.flatMap((role) => agentPlaces(role, typed[role])),
  ...typed.profiles.flatMap((profile) => [
    profile.key,
    `${profile.key}.name`,
    ...ROLES.flatMap((role) => agentPlaces(`${profile.key}.${role}`, profile[role])),
  ]),
  ...(typed.pipeline === null ? [] : ['pipeline']),
  ...(typed.base.kind === 'branch' ? ['base'] : []),
  'branch_prefix',
  'pull_request.describe',
  'pull_request.draft',
  'pull_request.template',
  ...(typed.template === 'own' ? ['pull_request.own_template'] : []),
];
