// @ts-check
/**
 * A form whose file changed after the person began: what they typed is brought together with what the
 * file says now. Pure.
 */

import { ROLES, asInFile, isAlike, profileOf, typedWith, untouched, withOne, wordsOf } from './machine-setup-form.js';

/** @typedef {import('./machine-setup.js').Setup} Setup */
/** @typedef {import('./machine-setup-form.js').Role} Role */
/** @typedef {import('./machine-setup-form.js').SetupForm} SetupForm */
/** @typedef {import('./machine-setup-form.js').TypedProfile} TypedProfile */

/** What a person typed, or, where that is what the file said, what it says now. @template T @param {T} mine @param {T} old @param {T} next @returns {T} */
const pick = (mine, old, next) => (JSON.stringify(mine) === JSON.stringify(old) ? next : mine);

/** Whether two profiles say the same. @param {Pick<TypedProfile, Role> | null} one @param {Pick<TypedProfile, Role> | null} other */
const saysSame = (one, other) => ROLES.every((role) => isAlike(one?.[role] ?? null, other?.[role] ?? null));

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
  const isMade = (profile) => late.some((one) => one.name === profile.name.trim() && saysSame(profile, one));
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

/** Whether a profile is made of another one. @param {TypedProfile} profile */
const isOfAnother = ({ was, name }) => was !== null && was !== name.trim();

/** Whether a profile took the name that another one had. @param {TypedProfile} profile @param {Setup} before */
const takesName = (profile, before) => isOfAnother(profile) && profileOf(profile.name.trim(), before) !== null;

/** The names of profiles that none has any more, as each went to another name. @param {readonly TypedProfile[]} typed */
const givenUp = (typed) => typed.filter(isOfAnother).map(({ was }) => was ?? '').filter((was) => !typed.some(({ name }) => name.trim() === was));

/**
 * Whether names of a file changed hands as they were sent, by how it stands since; `null` where it does
 * not tell. A file is changed as a whole, so one name that tells is enough, unless another gainsays it:
 * each tells by its words, where these are others than it had, and a new one also by not being there. One
 * that was given up tells against it by being there still. That it is gone tells nothing alone, as
 * somebody else can have deleted it.
 * @param {Setup} before
 * @param {readonly TypedProfile[]} typed
 * @param {Setup} now
 * @returns {boolean | null}
 */
function changedHands(before, typed, now) {
  const signs = typed.flatMap((profile) => {
    const [had, has] = [before, now].map((setup) => profileOf(profile.name.trim(), setup) ?? null);
    if (!has) {
      return had ? [] : [false];
    }
    const isSent = saysSame(has, profile);
    return isSent === (had ? saysSame(has, had) : false) ? [] : [isSent];
  });
  const left = givenUp(typed).map((name) => profileOf(name, now) !== null);
  const [isTold, isDenied] = [signs.includes(true), signs.includes(false) || left.includes(true)];
  if (isTold) {
    return isDenied ? null : true;
  }
  return isDenied && !left.includes(false) ? false : null;
}

/**
 * Whether a file that is another since does not tell if the names that were to change hands did: asked for
 * again, a swap that was made would be taken back.
 * @param {SetupForm} form as it was sent
 * @param {import('./machine-setup.js').Standing} standing how the file stands now
 */
export const isUntold = ({ standing: { setup: before }, typed: { profiles } }, { setup: now }) => profiles.some((profile) => takesName(profile, before))
  && changedHands(before, profiles, now) === null;

/**
 * Profiles whose names changed hands, as they are asked for from now on: one that took a name is its own,
 * and one with a new name is made of none that went elsewhere.
 * @param {readonly TypedProfile[]} profiles
 * @param {Setup} before
 * @returns {readonly TypedProfile[]}
 */
function inPlace(profiles, before) {
  const stayed = profiles.filter((profile) => !isOfAnother(profile)).map(({ was }) => was);
  return profiles.map((profile) => {
    if (takesName(profile, before)) {
      return { ...profile, was: profile.name.trim() };
    }
    return stayed.includes(profile.was) ? profile : { ...profile, was: null };
  });
}

/**
 * The same where nobody knows whether they did: the file has the names that were taken, and those that were
 * given up for it. Every other profile stays as it was typed.
 * @param {readonly TypedProfile[]} profiles
 * @param {Setup} before
 * @param {Setup} now
 * @returns {readonly TypedProfile[]}
 */
function asFiled(profiles, before, now) {
  const mine = inPlace(profiles, before).flatMap((profile, at) => {
    const typed = profiles[at];
    if (typed === undefined || !takesName(typed, before)) {
      return [profile];
    }
    const filed = profileOf(profile.name.trim(), now);
    return filed === null ? [] : [{ ...profile, ...asInFile(filed) }];
  });
  const left = givenUp(profiles);
  const back = now.profiles.filter(({ name }) => left.includes(name) && !mine.some((one) => one.name.trim() === name));
  return back.reduce((all, one) => withOne(all, asInFile(one)), /** @type {readonly TypedProfile[]} */ (mine));
}

/**
 * What of the typed profiles is still to be asked for.
 * @param {SetupForm} form
 * @param {import('./machine-setup.js').Standing} standing how the file stands now
 * @returns {readonly TypedProfile[]}
 */
function stillAsked(form, standing) {
  const { standing: { setup: before }, typed: { profiles } } = form;
  if (isUntold(form, standing)) {
    return asFiled(profiles, before, standing.setup);
  }
  const isMade = profiles.some((profile) => takesName(profile, before)) && changedHands(before, profiles, standing.setup) === true;
  return isMade ? inPlace(profiles, before) : profiles;
}

/**
 * What a person typed when the file changed after they began: their words where they typed any, and the
 * file's own in every other place. An agent is one place: its model is a model of its program. So is a
 * template with the text it fills: one that the person chose or wrote keeps that text on. Names that
 * changed hands already do not change them again.
 * @param {SetupForm} form
 * @param {import('./machine-setup.js').Standing} standing how the file stands now
 * @returns {SetupForm}
 */
export function movedTo(form, standing) {
  const { standing: { setup: before }, typed } = form;
  const { setup: now } = standing;
  const [was, is] = [untouched(before), untouched(now)];
  const fills = typed.template !== 'none' && (typed.template !== was.template || (typed.template === 'own' && typed.own !== was.own));
  return {
    standing,
    hasMoved: true,
    typed: typedWith({
      implementer: pick(typed.implementer, was.implementer, is.implementer),
      reviewer: pick(typed.reviewer, was.reviewer, is.reviewer),
      profiles: profilesMoved(stillAsked(form, standing), before, now),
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
