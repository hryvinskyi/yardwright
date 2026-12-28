// @ts-check
/**
 * A form whose file changed after the person began: what they typed is brought together with what the
 * file says now. Pure.
 */

import { ROLES, asInFile, isAlike, limitOf, profileOf, trimmed, typedWith, untouched, withOne, wordsOf } from './machine-setup-form.js';

/** @typedef {import('./machine-setup.js').Setup} Setup */
/** @typedef {import('./machine-setup.js').FileProfile} FileProfile */
/** @typedef {import('./machine-setup-form.js').Role} Role */
/** @typedef {import('./machine-setup-form.js').SetupForm} SetupForm */
/** @typedef {import('./machine-setup-form.js').TypedProfile} TypedProfile */

/** What a person typed, or, where that is what the file said, what it says now. @template T @param {T} mine @param {T} old @param {T} next @returns {T} */
const pick = (mine, old, next) => (JSON.stringify(mine) === JSON.stringify(old) ? next : mine);

/** @param {FileProfile | null} profile @param {Role} role */
const isTimed = (profile, role) => profile?.[role]?.isTimed ?? false;

/**
 * Whether two profiles of files are there and say the same, also of which agents have a time limit.
 * @param {FileProfile | null} one
 * @param {FileProfile | null} other
 */
const saysSame = (one, other) => one !== null && other !== null
  && ROLES.every((role) => isAlike(one[role], other[role]) && isTimed(one, role) === isTimed(other, role));

/** The profile of a file that this one is made of. @param {TypedProfile} profile @param {Setup} setup */
const originOf = ({ was }, setup) => (was === null ? null : profileOf(was, setup));

/**
 * Whether a profile of a file has the agent that the typed one makes of the file `before`.
 * @param {FileProfile} there
 * @param {TypedProfile} typed
 * @param {Role} role
 * @param {Setup} before
 */
const hasAgentOf = (there, typed, role, before) => isAlike(typed[role], there[role])
  && (limitOf(typed, role, before) !== null) === isTimed(there, role);

/** Whether a profile that has its name still names the agent it named. @param {TypedProfile} profile @param {Role} role @param {Setup} before */
const isKept = (profile, role, before) => profile.name === profile.was
  && isAlike(profile[role], originOf(profile, before)?.[role] ?? null);

/** Whether nothing was typed of a profile. @param {TypedProfile} profile @param {Setup} before */
const isUntouched = (profile, before) => ROLES.every((role) => isKept(profile, role, before));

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
      && (saysSame(there, originOf(profile, before)) || ROLES.every((role) => hasAgentOf(there, profile, role, before)));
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
    const roleNow = (role) => pick(profile[role], wordsOf(originOf(profile, before)?.[role] ?? null), wordsOf(next[role]));
    return [{ ...profile, implementer: roleNow('implementer'), reviewer: roleNow('reviewer') }];
  };
  /** @type {readonly TypedProfile[]} */
  const mine = typed.flatMap(goesOn);
  const late = now.profiles.filter(({ name }) => profileOf(name, before) === null && !mine.some(({ was }) => was === name));
  return late.reduce((all, one) => withOne(all, asInFile(one)), mine);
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
  const typed = trimmed(form.typed);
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
      base: is.base === null ? null : pick(typed.base, was.base, is.base),
      prefix: pick(typed.prefix, was.prefix, is.prefix),
      describes: fills || pick(typed.describes, was.describes, is.describes),
      drafts: pick(typed.drafts, was.drafts, is.drafts),
      template: fills ? typed.template : pick(typed.template, was.template, is.template),
      own: pick(typed.own, was.own, is.own),
    }, {}),
  };
}

/**
 * Whether a file says all that a person typed, whoever wrote it there. A form that asks for nothing more does
 * not tell it: a base that was typed is not asked for where only the file can change it by now.
 * @param {SetupForm} form
 * @param {import('./machine-setup.js').Standing} standing how the file stands now
 */
export function saysAllOf(form, standing) {
  const { setup: before } = form.standing;
  const { setup: now } = standing;
  const typed = trimmed(form.typed);
  const { profiles, own, ...mine } = typed;
  const [was, is] = [untouched(before), untouched(now)];
  /** @param {keyof typeof mine | 'own'} place */
  const isSaid = (place) => [was, is].some((said) => JSON.stringify(typed[place]) === JSON.stringify(said[place]));
  /** @param {TypedProfile} profile */
  const isThere = (profile) => {
    const there = profileOf(profile.name, now);
    return there !== null && ROLES.every((role) => isKept(profile, role, before) || hasAgentOf(there, profile, role, before));
  };
  const places = /** @type {(keyof typeof mine)[]} */ (Object.keys(mine));
  return places.every(isSaid)
    && (typed.template !== 'own' || isSaid('own'))
    && profiles.every((profile) => isUntouched(profile, before) || isThere(profile));
}
