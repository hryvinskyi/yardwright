// @ts-check
/** The fields that say what a project is called, and what is said when the server does not take one. */

import { LONGEST_SLUG } from './project-slug.js';
import { tr } from './translate.js';

/** The most characters of a name. */
export const LONGEST_NAME = 60;

/** A field that a form of a project can be refused for. @typedef {'name' | 'slug'} ProjectField */

/** What a refusal of each field says. @type {Readonly<Record<ProjectField, string>>} */
export const RULES = Object.freeze({
  name: tr('A name is one line of {most} characters at most, with no invisible ones.', { most: LONGEST_NAME }),
  slug: tr('A slug is small letters, digits and -, {most} at most, with a letter or a digit first.', { most: LONGEST_SLUG }),
});

/**
 * The field a refusal is about; `null` where it is about none.
 * @param {import('./project-change.js').Refusal | null} refusal
 * @returns {ProjectField | null}
 */
export const fieldOf = (refusal) => {
  const named = refusal?.code === 'invalid_request' ? refusal.details.field : null;
  return named === 'slug' || named === 'name' ? named : null;
};
