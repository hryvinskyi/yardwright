// @ts-check
/** What an agent does in a run of a machine. Pure. */

import { tr } from './translate.js';

/** @typedef {'implementer' | 'reviewer'} Role */

/** @type {readonly Role[]} */
export const ROLES = Object.freeze(/** @type {const} */ (['implementer', 'reviewer']));

/** What an agent does, as every form calls it. @type {Readonly<Record<Role, string>>} */
export const DOES = Object.freeze({ implementer: tr('Work'), reviewer: tr('Review') });
