// @ts-check
/**
 * A form whose file changed after the person began: what they typed is brought together with what the
 * file says now. Pure.
 */

import { ROLES } from './machine-roles.js';
import { asInFile, originOfRest, profileOf, restOf, trimmed, typedWith, untouched, withOne } from './machine-setup-form.js';

/** @typedef {import('./machine-setup.js').Setup} Setup */
/** @typedef {import('./machine-setup.js').FileProfile} FileProfile */
/** @typedef {import('./machine-roles.js').Role} Role */
/** @typedef {import('./machine-setup-form.js').SetupForm} SetupForm */
/** @typedef {import('./machine-setup-form.js').Typed} Typed */
/** @typedef {import('./machine-setup-form.js').TypedProfile} TypedProfile */

/** Whether two things say the same, also of what this form does not change. @template T @param {T} one @param {T} other */
const isSame = (one, other) => JSON.stringify(one) === JSON.stringify(other);

/**
 * What was typed, with what this form does not change as it was in the file `before`: the person saw it
 * there, beside their words, and went on.
 * @param {Typed} typed
 * @param {Setup} before
 * @returns {Typed}
 */
function lookedOver(typed, before) {
  /** @param {TypedProfile} profile @param {Role} role */
  const seen = (profile, role) => {
    const agent = profile[role];
    return agent === null ? null : { ...agent, ...restOf(originOfRest(profile, role, before).agent) };
  };
  return {
    ...typed,
    implementer: { ...typed.implementer, ...restOf(before.implementer) },
    reviewer: { ...typed.reviewer, ...restOf(before.reviewer) },
    profiles: typed.profiles.map((profile) => ({ ...profile, implementer: seen(profile, 'implementer'), reviewer: seen(profile, 'reviewer') })),
    base: typed.base.kind === 'branch' && before.base.kind === 'branch' ? { ...before.base, branch: typed.base.branch } : typed.base,
  };
}

/** What a person typed, or, where that is what the file said, what it says now. @template T @param {T} mine @param {T} old @param {T} next @returns {T} */
const pick = (mine, old, next) => (isSame(mine, old) ? next : mine);

/**
 * Whether two profiles are there and name the same agents.
 * @param {Pick<FileProfile, Role> | null} one
 * @param {Pick<FileProfile, Role> | null} other
 */
const saysSame = (one, other) => one !== null && other !== null && ROLES.every((role) => isSame(one[role], other[role]));

/** The profile of a file that this one is made of. @param {TypedProfile} profile @param {Setup} setup */
const originOf = ({ was }, setup) => (was === null ? null : profileOf(was, setup));

/** Whether nothing was typed of a profile. @param {TypedProfile} profile @param {Setup} before */
const isUntouched = (profile, before) => profile.name === profile.was && saysSame(profile, originOf(profile, before));

/**
 * The profiles as the person has them once the file changed. One that only the file had stays as the file
 * has it now. One that the person renamed or copied, and somebody else gave that name or made too, is the
 * one of the file. One whose origin is there no more goes on in what has its name now, with the agents
 * that were typed, or becomes a new one. One that the file got meanwhile is there too, also beside
 * another of its name: which of the two goes is the person's to say.
 * @param {readonly TypedProfile[]} typed
 * @param {Setup} before
 * @param {Setup} now
 * @returns {readonly TypedProfile[]}
 */
function profilesMoved(typed, before, now) {
  /** Whether that name says something else now. @param {string} name */
  const isNews = (name) => profileOf(name, now) !== null && !saysSame(profileOf(name, now), profileOf(name, before));
  /** Whether the file has it under its new name. @param {TypedProfile} profile */
  const isGiven = (profile) => {
    const there = profileOf(profile.name, now);
    return there !== null && profile.name !== profile.was && isNews(profile.name)
      && (saysSame(there, originOf(profile, before)) || saysSame(there, profile));
  };
  /** Whether what it is made of is under its old name no more. @param {TypedProfile} profile */
  const isGone = ({ was }) => was !== null && (profileOf(was, now) === null || typed.some((one) => one.name === was && isGiven(one)));
  /** Whether no other is made of what has the name of this one. @param {TypedProfile} profile */
  const isAlone = ({ key, name }) => typed.every((one) => one.key === key || one.was !== name || isGiven(one) || isGone(one));

  /** @param {TypedProfile} profile @returns {readonly TypedProfile[]} */
  const goesOn = (profile) => {
    const { name, was } = profile;
    if (isGiven(profile) || (name !== was && isGone(profile) && isNews(name) && isAlone(profile))) {
      return [{ ...profile, was: name }];
    }
    const next = isGone(profile) ? null : originOf(profile, now);
    if (next === null) {
      return isUntouched(profile, before) ? [] : [{ ...profile, was: null }];
    }
    /** @param {Role} role */
    const roleNow = (role) => pick(profile[role], originOf(profile, before)?.[role] ?? null, next[role]);
    return [{ ...profile, implementer: roleNow('implementer'), reviewer: roleNow('reviewer') }];
  };
  /** @type {readonly TypedProfile[]} */
  const mine = typed.flatMap(goesOn);
  const late = now.profiles.filter(({ name }) => profileOf(name, before) === null && !mine.some(({ was }) => was === name));
  return late.reduce((all, one) => withOne(all, asInFile(one), typed), mine);
}

/**
 * What a person typed when the file changed after they began: their words where they typed any, and the
 * file's own in every other place. An agent is one place: its model is a model of its program. So is a
 * template with the text it fills: one that the person chose or wrote keeps that text on. Of a renamed
 * profile whose old name is gone or another's, every agent counts as typed. Names that the file got
 * meanwhile are not asked for again. Where its words do not tell, they are, so the change that was sent must
 * not have been made.
 * @param {SetupForm} form
 * @param {import('./machine-setup.js').Standing} standing how the file stands now
 * @returns {SetupForm}
 */
export function movedTo(form, standing) {
  const { setup: before } = form.standing;
  const typed = lookedOver(trimmed(form.typed), before);
  const { setup: now } = standing;
  const [was, is] = [untouched(before), untouched(now)];
  const fills = typed.template !== 'none' && (typed.template !== was.template || (typed.template === 'own' && typed.own !== was.own));
  return {
    standing,
    hasMoved: true,
    typed: typedWith({
      implementer: pick(typed.implementer, was.implementer, is.implementer),
      reviewer: pick(typed.reviewer, was.reviewer, is.reviewer),
      profiles: profilesMoved(typed.profiles, before, now),
      pipeline: pick(typed.pipeline, was.pipeline, is.pipeline),
      base: pick(typed.base, was.base, is.base),
      prefix: pick(typed.prefix, was.prefix, is.prefix),
      describes: fills || pick(typed.describes, was.describes, is.describes),
      drafts: pick(typed.drafts, was.drafts, is.drafts),
      template: fills ? typed.template : pick(typed.template, was.template, is.template),
      own: pick(typed.own, was.own, is.own),
    }, {}),
  };
}
