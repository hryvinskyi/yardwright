// @ts-check
/**
 * The form that changes how the runs of a machine work: what a person typed into it, beside what the
 * file of the machine says. Pure, so that what is asked of the machine is proven without a page.
 *
 * What a field is refused for comes back by its place, such as `profiles.0.reviewer.model`. A profile
 * keeps its key while others come and go, so a place of the form names it by that: `p3.reviewer.model`.
 */

import { UNKNOWN_PROGRAM } from './machine-setup.js';

/** @typedef {import('./machine-setup.js').SetAgent} SetAgent */
/** @typedef {import('./machine-setup.js').FileAgent} FileAgent */
/** @typedef {import('./machine-setup.js').FileProfile} FileProfile */
/** @typedef {import('./machine-setup.js').Setup} Setup */
/** @typedef {import('./machine-setup.js').Standing} Standing */
/** @typedef {import('./machine-setup.js').Program} Program */

/** The two agents of a run. @typedef {'implementer' | 'reviewer'} Role */

/** @type {readonly Role[]} */
export const ROLES = Object.freeze(/** @type {const} */ (['implementer', 'reviewer']));

/**
 * A profile as it is typed; `was` is the one of the file it is made of, `null` for a new one, and a role
 * that is `null` stays as it is without the profile.
 * @typedef {{ key: string, was: string | null, name: string, implementer: SetAgent | null, reviewer: SetAgent | null }} TypedProfile
 */

/**
 * What a person typed. What the file says is there as it says it, `null` where it cannot be changed here.
 * @typedef {object} Typed
 * @property {SetAgent} implementer
 * @property {SetAgent} reviewer
 * @property {readonly TypedProfile[]} profiles
 * @property {string | null} pipeline
 * @property {string | null} base the branch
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

/** An agent, if there is one, without what else the file says of it. @param {SetAgent | null} agent */
export const wordsOf = (agent) => (agent === null ? null : words(agent));

/** Whether two agents, or two that are not there, are named alike. @param {SetAgent | null} one @param {SetAgent | null} other */
export const isAlike = (one, other) => JSON.stringify(wordsOf(one)) === JSON.stringify(wordsOf(other));

/** The branch that work begins from; `null` where only the file can change it. @param {import('./machine-setup.js').Base} base */
export const branchOf = (base) => (base.kind === 'branch' ? base.branch : null);

/** The profile the file has by that name. @param {string} name @param {Setup} setup */
export const profileOf = (name, { profiles }) => profiles.find((one) => one.name === name) ?? null;

/** A key that no profile of these has. @param {readonly TypedProfile[]} profiles */
const nextKey = (profiles) => `p${Math.max(0, ...profiles.map(({ key }) => Number(key.slice(1)))) + 1}`;

/**
 * The profiles with one more, last.
 * @param {readonly TypedProfile[]} profiles
 * @param {Omit<TypedProfile, 'key'>} profile
 * @returns {readonly TypedProfile[]}
 */
export const withOne = (profiles, profile) => [...profiles, { key: nextKey(profiles), ...profile }];

/** A profile of which nothing was typed. @param {FileProfile} profile @returns {Omit<TypedProfile, 'key'>} */
export const asInFile = ({ name, implementer, reviewer }) => ({ was: name, name, implementer: wordsOf(implementer), reviewer: wordsOf(reviewer) });

/** What a form says that nothing was typed into. @param {Setup} setup @returns {Typed} */
export const untouched = (setup) => ({
  implementer: words(setup.implementer),
  reviewer: words(setup.reviewer),
  profiles: setup.profiles.reduce((all, one) => withOne(all, asInFile(one)), /** @type {readonly TypedProfile[]} */ ([])),
  pipeline: setup.pipeline,
  base: branchOf(setup.base),
  prefix: setup.prefix,
  describes: setup.describes,
  drafts: setup.drafts,
  template: setup.template,
  own: setup.own,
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

/** @param {Typed} typed @param {string} key @param {Partial<Omit<TypedProfile, 'key'>>} change @returns {Typed} */
export const withProfile = (typed, key, change) => typedWith(typed, {
  profiles: typed.profiles.map((one) => (one.key === key ? { ...one, ...change } : one)),
});

/** A new profile, whose name the person gives it. @param {Typed} typed @returns {Typed} */
export const withNewProfile = (typed) => typedWith(typed, {
  profiles: withOne(typed.profiles, { was: null, name: '', implementer: { ...NOBODY }, reviewer: null }),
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

/** The agent a role gets from a profile, or, when it leaves the role, none. @param {boolean} names */
export const roleNamed = (names) => (names ? { ...NOBODY } : null);

/** What the file says of a role of the profile that this one is made of. @param {TypedProfile} profile @param {Role} role @param {Setup} setup @returns {FileAgent | null} */
const inFile = ({ was }, role, setup) => (was === null ? null : profileOf(was, setup)?.[role] ?? null);

/**
 * Whose time limit of the file an agent of a profile works by: its own, or, once the profile begins to
 * name the agent, that of the usual one; `null` for none.
 * @param {TypedProfile} profile
 * @param {Role} role
 * @param {Setup} setup
 * @returns {'its' | 'usual' | null}
 */
export const limitOf = (profile, role, setup) => {
  if (profile[role] === null) {
    return null;
  }
  const set = inFile(profile, role, setup);
  if (set !== null) {
    return set.isTimed ? 'its' : null;
  }
  return setup[role].isTimed ? 'usual' : null;
};

/** An agent without the blank space around its words. @param {SetAgent} agent @returns {SetAgent} */
const tidyAgent = ({ program, model, effort }) => ({ program, model: model.trim(), effort });

/**
 * What was typed as the machine takes it: without the blank space around the words, and with a template
 * only where it is used.
 * @param {Typed} typed
 * @returns {Typed}
 */
const tidy = (typed) => ({
  ...typed,
  implementer: tidyAgent(typed.implementer),
  reviewer: tidyAgent(typed.reviewer),
  profiles: typed.profiles.map((profile) => ({
    ...profile,
    name: profile.name.trim(),
    implementer: profile.implementer === null ? null : tidyAgent(profile.implementer),
    reviewer: profile.reviewer === null ? null : tidyAgent(profile.reviewer),
  })),
  base: typed.base?.trim() ?? null,
  prefix: typed.prefix.trim(),
  own: typed.template === 'own' ? typed.own?.replaceAll('\r\n', '\n').trim() ?? null : null,
});

/** What profiles say, in whatever order they stand and whatever each is made of. @param {readonly TypedProfile[]} profiles */
const saidOf = (profiles) => {
  const named = new Map(profiles.map(({ name, implementer, reviewer }) => [name, { implementer, reviewer }]));
  return [profiles.length, [...named.keys()].sort().map((name) => [name, named.get(name)])];
};

/** What two forms say alike when they name the same. @param {Typed} typed */
const said = (typed) => {
  const { profiles, ...rest } = tidy(typed);
  return JSON.stringify([rest, saidOf(profiles)]);
};

/** Whether the file says what was typed. @param {Standing} standing @param {Typed} typed */
export const isSo = ({ setup }, typed) => said(untouched(setup)) === said(typed);

/** Whether the file has the profiles that were typed. @param {Setup} setup @param {Typed} typed */
export const hasProfiles = (setup, typed) => {
  const [its, mine] = [untouched(setup), typed].map((one) => JSON.stringify(saidOf(tidy(one).profiles)));
  return its === mine;
};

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
  const { implementer, reviewer, profiles, pipeline, base, prefix, describes, drafts, template, own } = tidy(typed);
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
    base: base === branchOf(setup.base) ? null : base,
    branch_prefix: given(prefix),
    pull_request: { describe: describes, draft: drafts, template, own_template: own === setup.own ? null : own },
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
export function stopOf({ standing: { setup }, typed }) {
  const changed = [
    ...ROLES.map((role) => ({ place: role, agent: typed[role], set: /** @type {SetAgent | null} */ (setup[role]) })),
    ...typed.profiles.flatMap((profile) => ROLES.map((role) => ({ place: `${profile.key}.${role}`, agent: profile[role], set: inFile(profile, role, setup) }))),
  ];
  const lost = changed.find(({ agent, set }) => agent?.program === UNKNOWN_PROGRAM && !isAlike(agent, set));
  return lost === undefined
    ? null
    : { place: `${lost.place}.program`, why: 'Choose the program: yw does not know the one that the file names, so it cannot be told anything new.' };
}

/** The place in the form of a field of the request that was made of it. @param {Typed} typed @param {string} field @returns {string} */
export const placeOf = ({ profiles }, field) => field.replace(/^profiles\.(\d+)/, (whole, index) => profiles[Number(index)]?.key ?? whole);

/**
 * How much an agent can be told to reason, from the least: what its program can be told, or, where
 * that is not known, what all those can that the machine chooses among.
 * @param {readonly Program[]} programs
 * @param {string} named the program of the agent
 * @param {string} [usual] the program that a profile leaves the role when it names none
 * @returns {readonly string[]}
 */
export function effortsOf(programs, named, usual = '') {
  const id = named === '' ? usual : named;
  const isOpen = id === '' || id === UNKNOWN_PROGRAM;
  const [first = [], ...others] = programs.filter((one) => (isOpen ? !one.isExplicit : one.id === id)).map(({ efforts }) => efforts);
  return first.filter((level) => others.every((efforts) => efforts.includes(level)));
}

/**
 * An agent told to work in another program: a model is one of its program, and so is how much it reasons
 * where the other cannot be told that.
 * @param {SetAgent} agent
 * @param {string} program
 * @param {readonly Program[]} programs
 * @param {string} [usual]
 * @returns {SetAgent}
 */
export const inProgram = ({ effort }, program, programs, usual) => ({
  program,
  model: '',
  effort: effortsOf(programs, program, usual).includes(effort) ? effort : '',
});

/**
 * What the file starts to say that no older yw can read: such a yw refuses the whole file.
 * @param {SetupForm} form
 */
export const isNewToOlder = ({ standing: { setup }, typed }) => (typed.prefix !== '' && setup.prefix === '') || (typed.template === 'own' && setup.template !== 'own');

/** The runs that would not go on, as their pull requests are described and the file is to describe none. @param {SetupForm} form */
export const leftWithout = ({ standing: { setup, described }, typed }) => (setup.describes && !typed.describes ? described : []);

/** The places of an agent of the form. @param {string} role @param {SetAgent | null} agent */
const agentPlaces = (role, agent) => (agent === null ? [] : [role, ...Object.keys(agent).map((word) => `${role}.${word}`)]);

/** The places that a form shows, so that what is said of any other finds somewhere to be read. @param {Typed} typed @returns {readonly string[]} */
export const placesOf = (typed) => [
  ...ROLES.flatMap((role) => agentPlaces(role, typed[role])),
  ...typed.profiles.flatMap((profile) => [
    profile.key,
    `${profile.key}.name`,
    ...ROLES.flatMap((role) => agentPlaces(`${profile.key}.${role}`, profile[role])),
  ]),
  ...(typed.pipeline === null ? [] : ['pipeline']),
  ...(typed.base === null ? [] : ['base']),
  'branch_prefix',
  'pull_request.describe',
  'pull_request.draft',
  'pull_request.template',
  ...(typed.template === 'own' ? ['pull_request.own_template'] : []),
];
