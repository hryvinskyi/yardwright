// @ts-check
/** A change that a person asks for on the page of the project, and what came of it. */

import { SESSION_ENDED, refusalText } from './kanban-outcomes.js';

/** What the server said against a change. @typedef {{ code: string, details: Readonly<Record<string, unknown>> }} Refusal */

/**
 * What a change came to: made, with what it answered; not made, and why, with the server's refusal where
 * there was one; or `lost`, because no answer came and it may be made all the same.
 * @template T
 * @typedef {{ kind: 'made', value: T } | { kind: 'refused', why: string, refusal: Refusal | null } | { kind: 'lost', why: string }} Outcome
 */

/**
 * The way changes are made.
 * @param {object} deps
 * @param {(change: import('./server-door.js').Change) => Promise<import('./server-door.js').ChangeOutcome>} deps.send
 * @param {() => void} deps.onSignedOut
 */
export const changesWith = ({ send, onSignedOut }) =>
  /**
   * @template T
   * @param {import('./server-door.js').Change} change
   * @param {(body: unknown) => T} parse
   * @param {string} unanswered what is said when no answer came
   * @returns {Promise<Outcome<T>>}
   */
  async (change, parse, unanswered) => {
    const outcome = await send(change);
    switch (outcome.kind) {
      case 'ok':
        return { kind: 'made', value: parse(outcome.body) };
      case 'signed-out':
        onSignedOut();
        return { kind: 'refused', why: SESSION_ENDED, refusal: null };
      case 'refused':
        return { kind: 'refused', why: refusalText(outcome), refusal: outcome };
      default:
        return { kind: 'lost', why: unanswered };
    }
  };
