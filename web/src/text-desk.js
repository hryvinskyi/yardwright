// @ts-check
/**
 * The texts a person saved, where they add, change and delete them: what the server has, and what each
 * change came to. After a change the texts are read again, so what is shown is what the server kept. A
 * change that got no answer reads nothing: it may have been made, and sent again as it is it is made once.
 */

import { SESSION_ENDED, refusalText } from './kanban-outcomes.js';
import { nameAsKept } from './saved-texts.js';

/** @typedef {import('./saved-texts.js').SavedText} SavedText */

/** `failed`: they could not be read the last time, and `texts` is what was known before. @typedef {{ status: 'reading' | 'shown' | 'failed', texts: readonly SavedText[] }} KnownTexts */

/** @typedef {ReturnType<typeof textDesk>} TextDesk */

/** @param {string} name */
const addressOf = (name) => `/texts/${encodeURIComponent(name)}`;

/** Names that an address takes for steps in it, so the server never hears them. */
const STEPS = new Set(['.', '..']);
const NO_NAME = "The name of a saved text is 1 to 40 letters, digits, '-' and '_', with no spaces.";

/**
 * @param {Pick<import('./kanban-gateway.js').KanbanGateway, 'savedTexts' | 'send'> & {
 *   onChange: () => void,
 *   onSignedOut: () => void,
 * }} deps
 */
export function textDesk({ savedTexts, send, onChange, onSignedOut }) {
  /** @type {KnownTexts} */
  let state = { status: 'reading', texts: [] };
  let asked = 0;
  /** The read that was asked for last. */
  let newest = Promise.resolve();

  /** @param {number} turn how many reads were asked for with this one */
  const answered = async (turn) => {
    const outcome = await savedTexts(new AbortController().signal);
    if (turn !== asked) {
      // What it says is old by now. Whoever waits for it waits for what is shown.
      await newest;
      return;
    }
    if (outcome.kind === 'signed-out') {
      onSignedOut();
      return;
    }
    state = outcome.kind === 'ok' ? { status: 'shown', texts: outcome.value } : { ...state, status: 'failed' };
    onChange();
  };

  /** Reads what the server has. */
  const read = () => {
    asked += 1;
    newest = answered(asked);
    return newest;
  };

  /**
   * @param {import('./kanban-gateway.js').Change} change
   * @param {string} unanswered what is said when no answer came
   * @returns {Promise<string>} why it was not made; empty when it was
   */
  const make = async (change, unanswered) => {
    const outcome = await send(change);
    switch (outcome.kind) {
      case 'ok':
        await read();
        return '';
      case 'signed-out':
        onSignedOut();
        return SESSION_ENDED;
      case 'refused':
        return refusalText(outcome);
      default:
        return unanswered;
    }
  };

  return {
    state: () => state,
    read,

    /**
     * Saves a text, under its name as texts are kept by.
     * @param {SavedText} text
     * @param {string | null} insteadOf the name of the text it takes the place of; none for a new one
     */
    save: async ({ name, words }, insteadOf) => (STEPS.has(name) ? NO_NAME : make(
      { method: 'PUT', path: addressOf(nameAsKept(name)), body: { words, ...(insteadOf === null ? {} : { instead_of: insteadOf }) } },
      'No answer came, so it may or may not be saved. Save it again as it is: it is saved once.',
    )),

    /** Deletes a text. @param {string} name */
    forget: (name) => make(
      { method: 'DELETE', path: addressOf(name) },
      'No answer came, so it may or may not be deleted. Delete it again to be sure.',
    ),
  };
}
