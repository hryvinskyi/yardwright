// @ts-check
/**
 * A form whose file changed after the person began: what they typed is brought together with what the
 * file says now. Pure.
 */

import { ROLES, asInFile, hasProfiles, isAlike, profileOf, typedWith, untouched, withOne, wordsOf } from './machine-setup-form.js';

/** @typedef {import('./machine-setup.js').Setup} Setup */
/** @typedef {import('./machine-setup-form.js').Role} Role */
/** @typedef {import('./machine-setup-form.js').SetupForm} SetupForm */
/** @typedef {import('./machine-setup-form.js').Typed} Typed */
/** @typedef {import('./machine-setup-form.js').TypedProfile} TypedProfile */

/** What a person typed, or, where that is what the file said, what it says now. @template T @param {T} mine @param {T} old @param {T} next @returns {T} */
const pick = (mine, old, next) => (JSON.stringify(mine) === JSON.stringify(old) ? next : mine);

/**
 * The profiles as the person has them once the file changed. One that only the file had stays as the file
 * has it now; one the person made something else of, and the file has no more, becomes a new one. One that
 * the file got meanwhile is there too, also beside another of its name: which of the two goes is the
 * person's to say. Where both say the same, it is the one they made.
 * @param {readonly TypedProfile[]} typed
 * @param {Setup} before
 * @param {Setup} now
 * @returns {readonly TypedProfile[]}
 */
function profilesMoved(typed, before, now) {
  const late = now.profiles.filter(({ name }) => profileOf(name, before) === null);
  /** @param {TypedProfile} profile */
  const isMade = (profile) => late.some((one) => one.name === profile.name.trim() && ROLES.every((role) => isAlike(profile[role], one[role])));
  const mine = typed.flatMap((profile) => {
    if (isMade(profile)) {
      return [{ ...profile, was: profile.name.trim() }];
    }
    if (profile.was === null) {
      return [profile];
    }
    const old = profileOf(profile.was, before);
    const next = profileOf(profile.was, now);
    if (next === null) {
      const isTheirs = profile.name === profile.was && ROLES.every((role) => isAlike(profile[role], old?.[role] ?? null));
      return isTheirs ? [] : [{ ...profile, was: null }];
    }
    /** @param {Role} role */
    const roleNow = (role) => pick(profile[role], wordsOf(old?.[role] ?? null), wordsOf(next[role]));
    return [{ ...profile, implementer: roleNow('implementer'), reviewer: roleNow('reviewer') }];
  });
  return late.filter(({ name }) => !mine.some(({ was }) => was === name)).reduce((all, one) => withOne(all, asInFile(one)), /** @type {readonly TypedProfile[]} */ (mine));
}

/** What profiles are called. @param {{ profiles: readonly { name: string }[] }} of */
const namesOf = ({ profiles }) => new Set(profiles.map(({ name }) => name.trim()));

/**
 * Whether the profiles that were sent to a file were made, by how it stands since; `null` where it does not
 * tell. A name that came or went tells it, whoever changed the words of a profile meanwhile. Where the
 * names are the same as before, the words do, unless they were alike or are now neither the ones before
 * nor the ones that were sent.
 * @param {Setup} before
 * @param {Typed} typed
 * @param {Setup} now
 * @returns {boolean | null}
 */
function areMade(before, typed, now) {
  const [had, sent, has] = [namesOf(before), namesOf(typed), namesOf(now)];
  const others = [...new Set([...had, ...sent])].filter((name) => had.has(name) !== sent.has(name));
  if (others.length > 0) {
    const made = others.filter((name) => has.has(name) === sent.has(name));
    return made.length === others.length || (made.length === 0 ? false : null);
  }
  const isAsSent = hasProfiles(now, typed);
  return hasProfiles(before, typed) || isAsSent === hasProfiles(now, untouched(before)) ? null : isAsSent;
}

/**
 * Whether a file that is another since does not tell if a profile that was made of another one is there: to
 * ask for it again could take it back.
 * @param {SetupForm} form as it was sent
 * @param {import('./machine-setup.js').Standing} standing how the file stands now
 */
export const isUntold = ({ standing: { setup: before }, typed }, { setup: now }) => typed.profiles.some(({ was, name }) => was !== null && was !== name.trim())
  && areMade(before, typed, now) === null;

/**
 * Profiles that were made, as they are asked for from now on: one that took the name of another is its own,
 * and one whose name is new is made of none that went elsewhere.
 * @param {readonly TypedProfile[]} profiles
 * @param {Setup} before
 * @returns {readonly TypedProfile[]}
 */
function inPlace(profiles, before) {
  const stayed = profiles.filter(({ was, name }) => was === name.trim()).map(({ was }) => was);
  return profiles.map((profile) => {
    const name = profile.name.trim();
    if (profileOf(name, before) !== null) {
      return { ...profile, was: name };
    }
    return stayed.includes(profile.was) ? profile : { ...profile, was: null };
  });
}

/**
 * What a person typed when the file changed after they began: their words where they typed any, and the
 * file's own in every other place. An agent is one place: its model is a model of its program. So is a
 * template with the text it fills: one that the person chose or wrote keeps that text on. Profiles that
 * were made are not asked for again.
 * @param {SetupForm} form
 * @param {import('./machine-setup.js').Standing} standing how the file stands now
 * @returns {SetupForm}
 */
export function movedTo({ standing: { setup: before }, typed }, standing) {
  const { setup: now } = standing;
  const [was, is] = [untouched(before), untouched(now)];
  const fills = typed.template !== 'none' && (typed.template !== was.template || (typed.template === 'own' && typed.own !== was.own));
  return {
    standing,
    hasMoved: true,
    typed: typedWith({
      implementer: pick(typed.implementer, was.implementer, is.implementer),
      reviewer: pick(typed.reviewer, was.reviewer, is.reviewer),
      profiles: profilesMoved(areMade(before, typed, now) === true ? inPlace(typed.profiles, before) : typed.profiles, before, now),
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
