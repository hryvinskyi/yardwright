// @ts-check
/**
 * The mail address of the person, where they set it, confirm it and let a link sent there sign them in. What
 * the server has is read again after every change, also after one it refused or did not answer: a code may
 * have ended with it, and so may the time in which the address can be changed.
 */

import { SESSION_ENDED, refusalText } from './kanban-outcomes.js';
import { newestRead } from './newest-read.js';
import { tr, trCount } from './translate.js';

/** @typedef {import('./mail-address.js').MailAddress} MailAddress */

/** What is known of the address; `null` before the first answer. @typedef {{ isFailed: boolean, mail: MailAddress | null }} Known */

/** @typedef {ReturnType<typeof mailDesk>} MailDesk */

/** What a refusal says to somebody who has one address and no other channel in sight. @type {Readonly<Record<string, (details: Readonly<Record<string, unknown>>) => string>>} */
const REFUSALS = Object.freeze({
  channel_unreachable: () => tr('The mail with the code could not be sent. Check the address and try again. If it is right, tell whoever runs your server.'),
  code_too_soon: () => tr('A code was sent less than a minute ago. Wait a little and ask again.'),
  confirm_wrong: ({ left }) => trCount('That code is wrong. You can try once more.', 'That code is wrong. You can try {count} more times.', Number(left)),
  confirm_expired: () => tr('That code is too old. Ask for another one.'),
  confirm_exhausted: () => tr('That code is wrong, and it was the last try. Ask for another code.'),
  nothing_to_confirm: () => tr('No address waits for a code. Set it again.'),
});

const NO_ANSWER = tr('No answer came, so this may or may not be done. What you see here now is what the server has.');

/**
 * @param {object} deps
 * @param {(signal: AbortSignal) => Promise<import('./server-door.js').ReadOutcome<MailAddress>>} deps.ask
 * @param {import('./kanban-gateway.js').KanbanGateway['send']} deps.send
 * @param {() => void} deps.onChange
 * @param {() => void} deps.onSignedOut
 */
export function mailDesk({ ask, send, onChange, onSignedOut }) {
  /** @type {Known} */
  let known = { isFailed: false, mail: null };
  const read = newestRead({
    ask,
    onAnswer: (outcome) => {
      known = outcome.kind === 'ok' ? { isFailed: false, mail: outcome.value } : { ...known, isFailed: true };
      onChange();
    },
    onSignedOut,
  });

  /** @param {import('./kanban-gateway.js').Change} change @returns {Promise<string>} why it was not made; empty when it was */
  const make = async (change) => {
    const outcome = await send(change);
    if (outcome.kind === 'signed-out') {
      onSignedOut();
      return SESSION_ENDED;
    }
    await read();
    if (outcome.kind === 'ok') {
      return '';
    }
    if (outcome.kind !== 'refused') {
      return NO_ANSWER;
    }
    const words = Object.hasOwn(REFUSALS, outcome.code) ? REFUSALS[outcome.code] : undefined;
    return words?.(outcome.details) ?? refusalText(outcome);
  };

  return {
    known: () => known,
    /** Reads what the server has. */
    read,
    /** Sets the address in place of the one there was, and has a code sent there. @param {string} address */
    set: (address) => make({ method: 'PUT', path: '/me/mail', body: { address } }),
    /** Confirms the address. @param {string} code */
    confirm: (code) => make({ method: 'POST', path: '/me/mail/confirm', body: { code } }),
    /** Lets a link sent to the address sign the person in. @param {string} address as they were shown it */
    allow: (address) => make({ method: 'PUT', path: '/me/mail/signs-in', body: { signs_in: true, address } }),
    disallow: () => make({ method: 'PUT', path: '/me/mail/signs-in', body: { signs_in: false } }),
    remove: () => make({ method: 'DELETE', path: '/me/mail' }),
  };
}
