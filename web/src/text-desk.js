// @ts-check
/** The texts a person saved, where they add, change and delete them. */

import { keptDesk } from './kept-desk.js';
import { nameAsKept } from './saved-texts.js';
import { tr } from './translate.js';

/** @typedef {import('./saved-texts.js').SavedText} SavedText */

/** @typedef {ReturnType<typeof textDesk>} TextDesk */

/** @param {string} name */
const addressOf = (name) => `/texts/${encodeURIComponent(name)}`;

/** Names that an address takes for steps in it, so the server never hears them. */
const STEPS = new Set(['.', '..']);
const NO_NAME = tr("The name of a saved text is 1 to 40 letters, digits, '-' and '_', with no spaces.");

/** @param {import('./kept-desk.js').KeptDeps<SavedText>} deps */
export function textDesk(deps) {
  const { state, read, make } = keptDesk(deps);
  return {
    state,
    read,

    /**
     * Saves a text, under its name as texts are kept by.
     * @param {SavedText} text
     * @param {SavedText | null} insteadOf the text it takes the place of; none for a new one
     */
    save: async ({ name, words }, insteadOf) => (STEPS.has(name) ? NO_NAME : make(
      { method: 'PUT', path: addressOf(nameAsKept(name)), body: { words, ...(insteadOf === null ? {} : { instead_of: insteadOf.name }) } },
      tr('No answer came, so it may or may not be saved. Save it again as it is: it is saved once.'),
    )),

    /** Deletes a text. @param {string} name */
    forget: (name) => make(
      { method: 'DELETE', path: addressOf(name) },
      tr('No answer came, so it may or may not be deleted. Delete it again to be sure.'),
    ),
  };
}
