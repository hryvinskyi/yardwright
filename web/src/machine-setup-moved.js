// @ts-check
/**
 * A form whose file changed after the person began: what they typed is brought together with what the
 * file says now. Pure.
 */

import { ROLES, asInFile, branchOf, isAlike, profileOf, trimmed, typedWith, untouched, withOne, wordsOf } from './machine-setup-form.js';

/** @typedef {import('./machine-setup.js').Setup} Setup */
/** @typedef {import('./machine-setup-form.js').Role} Role */
/** @typedef {import('./machine-setup-form.js').SetupForm} SetupForm */
/** @typedef {import('./machine-setup-form.js').TypedProfile} TypedProfile */

/** What a person typed, or, where that is what the file said, what it says now. @template T @param {T} mine @param {T} old @param {T} next @returns {T} */
const pick = (mine, old, next) => (JSON.stringify(mine) === JSON.stringify(old) ? next : mine);

/** What a profile says of its agents. @typedef {{ readonly [R in Role]: import('./machine-setup.js').SetAgent | null }} Agents */

/** Whether two profiles are there and say the same. @param {Agents | null} one @param {Agents | null} other */
const saysSame = (one, other) => one !== null && other !== null && ROLES.every((role) => isAlike(one[role], other[role]));

/** The profile of a file that this one is made of. @param {TypedProfile} profile @param {Setup} setup */
const originOf = ({ was }, setup) => (was === null ? null : profileOf(was, setup));

/**
 * A profile with those that change names together with it: one has the name that another had.
 * @param {TypedProfile} profile
 * @param {readonly TypedProfile[]} typed
 */
function togetherWith(profile, typed) {
  const all = [profile];
  for (const { was, name } of all) {
    all.push(...typed.filter((one) => !all.includes(one) && (one.name === was || one.was === name)));
  }
  return all;
}

/**
 * Whether somebody else gave the file the names that these profiles were to get: what one of them said
 * stands under its new name by now, and nothing of it stayed under an old one. A name whose profile said
 * the same before does not tell whether it is another one now.
 * @param {readonly TypedProfile[]} together
 * @param {Setup} before
 * @param {Setup} now
 */
function areNamed(together, before, now) {
  const renamed = together.filter(({ name, was }) => name !== was);
  const isTold = renamed.every((one) => !saysSame(originOf(one, before), profileOf(one.name, before)));
  const hasCome = renamed.some((one) => saysSame(originOf(one, before), profileOf(one.name, now)));
  const hasStayed = together.some((one) => {
    const next = together.find(({ name }) => name === one.was);
    return saysSame(originOf(one, now), originOf(one, before)) && next?.was !== one.was;
  });
  return isTold && hasCome && !hasStayed;
}

/**
 * The profiles as the person has them once the file changed. One that only the file had stays as the file
 * has it now. One the person made something else of, and the file has no more, goes on in the one that has
 * its name there and was changed too, or else becomes a new one. One that the file got meanwhile is there
 * too, also beside another of its name: which of the two goes is the person's to say. Where both say the
 * same, they are one, and so are those that somebody else gave the names that the person gave them.
 * @param {readonly TypedProfile[]} typed
 * @param {Setup} before
 * @param {Setup} now
 * @returns {readonly TypedProfile[]}
 */
function profilesMoved(typed, before, now) {
  /** @param {TypedProfile} profile @returns {readonly TypedProfile[]} */
  const goesOn = (profile) => {
    const { name, was } = profile;
    const there = profileOf(name, now);
    const old = originOf(profile, before);
    const isMade = saysSame(profile, there) && profileOf(name, before) === null;
    const isIt = isMade || (there !== null && areNamed(togetherWith(profile, typed), before, now));
    const next = isIt ? there : originOf(profile, now);
    if (next === null) {
      const isNews = there !== null && !saysSame(there, profileOf(name, before));
      const goesOnThere = was !== null && isNews && !typed.some((one) => one.was === name);
      return name === was && saysSame(profile, old) ? [] : [{ ...profile, was: goesOnThere ? name : null }];
    }
    /** @param {Role} role */
    const roleNow = (role) => pick(profile[role], wordsOf(old?.[role] ?? null), wordsOf(next[role]));
    return [{ ...profile, was: next.name, implementer: roleNow('implementer'), reviewer: roleNow('reviewer') }];
  };
  /** @type {readonly TypedProfile[]} */
  const mine = typed.flatMap(goesOn);
  const late = now.profiles.filter(({ name }) => profileOf(name, before) === null && !mine.some(({ was }) => was === name));
  return late.reduce((all, one) => withOne(all, asInFile(one)), mine);
}

/**
 * What a person typed when the file changed after they began: their words where they typed any, and the
 * file's own in every other place. An agent is one place: its model is a model of its program. So is a
 * template with the text it fills: one that the person chose or wrote keeps that text on. Names are asked
 * for as they were typed, so the change that was sent must not have been made.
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
 * Whether a base was typed that nothing asks for any more, since only the file can change it now.
 * @param {SetupForm} form
 * @param {import('./machine-setup.js').Standing} standing how the file stands now
 */
export const losesBase = (form, standing) => branchOf(standing.setup.base) === null && trimmed(form.typed).base !== branchOf(form.standing.setup.base);
