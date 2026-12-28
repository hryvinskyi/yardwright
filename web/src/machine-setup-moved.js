// @ts-check
/**
 * A form whose file changed after the person began: what they typed is brought together with what the
 * file says now. Pure.
 */

import { ROLES, asInFile, hasProfiles, isAlike, profileOf, typedWith, untouched, withOne, wordsOf } from './machine-setup-form.js';

/** @typedef {import('./machine-setup.js').Setup} Setup */
/** @typedef {import('./machine-setup-form.js').Role} Role */
/** @typedef {import('./machine-setup-form.js').SetupForm} SetupForm */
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

/** Profiles that are each made of the one of its name. @param {readonly TypedProfile[]} profiles @returns {readonly TypedProfile[]} */
const madeOfTheirOwn = (profiles) => profiles.map((profile) => ({ ...profile, was: profile.name.trim() }));

/**
 * Whether a file that is another since does not tell if the profiles that were sent to it were made: it
 * names them, and not what each was made of. So it is where it had the same names and words before, and,
 * after a change of which nothing was heard, where it has neither those nor the ones that were sent.
 * @param {SetupForm} form as it was sent
 * @param {import('./machine-setup.js').Standing} standing how the file stands now
 * @param {boolean} isHeard whether the machine answered
 */
export function isUntold({ standing: { setup: before }, typed }, { setup: now }, isHeard) {
  if (typed.profiles.every(({ was, name }) => was === name.trim())) {
    return false;
  }
  return hasProfiles(now, typed) ? hasProfiles(before, typed) : !isHeard && !hasProfiles(now, untouched(before));
}

/**
 * What a person typed when the file changed after they began: their words where they typed any, and the
 * file's own in every other place. An agent is one place: its model is a model of its program. So is a
 * template with the text it fills: one that the person chose or wrote keeps that text on. Profiles that
 * the file has got as they were typed are asked for no more.
 * @param {SetupForm} form
 * @param {import('./machine-setup.js').Standing} standing how the file stands now
 * @returns {SetupForm}
 */
export function movedTo({ standing: { setup: before }, typed }, standing) {
  const { setup: now } = standing;
  const [was, is] = [untouched(before), untouched(now)];
  const isMade = hasProfiles(now, typed) && !hasProfiles(before, typed);
  const fills = typed.template !== 'none' && (typed.template !== was.template || (typed.template === 'own' && typed.own !== was.own));
  return {
    standing,
    hasMoved: true,
    typed: typedWith({
      implementer: pick(typed.implementer, was.implementer, is.implementer),
      reviewer: pick(typed.reviewer, was.reviewer, is.reviewer),
      profiles: isMade ? madeOfTheirOwn(typed.profiles) : profilesMoved(typed.profiles, before, now),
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
