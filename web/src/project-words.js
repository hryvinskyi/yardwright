// @ts-check
/**
 * What the page of the project says of its people: whom to ask, what a member holds, what they left, and
 * what became of an invitation's mail; and what goes with the project once it is deleted.
 */

import { tr, trAnyOf, trCount, trList } from './translate.js';

/** @typedef {import('./project-gateway.js').Person} Person */

/** How a person is called: by their name, with the handle others write to. @param {{ name: string, handle: string }} person */
export const calledText = ({ name, handle }) => (name === handle ? handle : `${name} (${handle})`);

/** The admins, for those who have to ask one of them. @param {readonly Person[]} people */
export const adminsText = (people) => trAnyOf(people.filter(({ role }) => role === 'admin').map(calledText));

/** A line where there is something to tell. @param {number} n @param {() => string} line */
const line = (n, line) => (n === 0 ? [] : [line()]);

/** @param {number} invitations */
const withdrawnText = (invitations) => trCount(
  '1 invitation they made is withdrawn.',
  '{count} invitations they made are withdrawn.',
  invitations,
);

/**
 * What a member holds, each with what becomes of it once they are removed.
 * @param {import('./project-gateway.js').Holdings} holdings
 * @returns {readonly string[]}
 */
export const heldLines = ({ items, slots, worktrees, runsAtWork, savedTexts, invitations }) => {
  const lines = [
    ...line(items, () => trCount('1 item they hold becomes free.', '{count} items they hold become free.', items)),
    ...line(slots.length, () => (slots.length === 1
      ? tr('They leave the slot {slots}.', { slots: trList(slots) })
      : tr('They leave the slots {slots}.', { slots: trList(slots) }))),
    ...line(worktrees, () => trCount('1 worktree they hold is given back.', '{count} worktrees they hold are given back.', worktrees)),
    ...line(runsAtWork, () => trCount('1 run of theirs stops at its next request.', '{count} runs of theirs stop at their next request.', runsAtWork)),
    ...line(savedTexts, () => trCount('1 text they saved is deleted.', '{count} texts they saved are deleted.', savedTexts)),
    ...line(invitations, () => withdrawnText(invitations)),
  ];
  return lines.length === 0 ? [tr('They hold nothing now.')] : lines;
};

/**
 * What goes with the project once it is deleted, and what does not happen any more until then.
 * @param {import('./project-gateway.js').Stake} stake
 * @returns {readonly string[]}
 */
export const stakeLines = ({ people, items, runsAtWork, unsentWrites }) => [
  people === 1
    ? tr('You lose it, and your tokens for it stop working.')
    : trCount('1 person loses it, and their tokens for it stop working.', '{count} people lose it, and their tokens for it stop working.', people),
  ...line(items, () => trCount(
    '1 item goes, with all that was written and done for it.',
    '{count} items go, with all that was written and done for them.',
    items,
  )),
  ...line(runsAtWork, () => trCount(
    '1 run is at work. Stop it first, or it stops by itself and what it did stays on its machine.',
    '{count} runs are at work. Stop them first, or they stop by themselves and what they did stays on their machines.',
    runsAtWork,
  )),
  ...line(unsentWrites, () => trCount(
    '1 change waits to be written to your tracker. It waits until somebody keeps the project.',
    '{count} changes wait to be written to your tracker. They wait until somebody keeps the project.',
    unsentWrites,
  )),
];

/**
 * What a member left who was removed. It can be more or less than they held when it was asked for.
 * @param {import('./project-gateway.js').Removed} removed
 * @returns {readonly string[]}
 */
export const releasedLines = ({ items, slots: { held, waited, offered }, worktrees, tokens, sessions, invitations }) => {
  const awaited = [...waited, ...offered];
  const ended = [
    ...line(tokens, () => trCount('1 token', '{count} tokens', tokens)),
    ...line(sessions, () => trCount('1 browser session', '{count} browser sessions', sessions)),
  ];
  const lines = [
    ...items.map(({ label, title }) => tr('Free now: {label} {title}.', { label, title })),
    ...line(held.length, () => (held.length === 1
      ? tr('They left the slot {slots}.', { slots: trList(held) })
      : tr('They left the slots {slots}.', { slots: trList(held) }))),
    ...line(awaited.length, () => (awaited.length === 1
      ? tr('They wait no more for the slot {slots}.', { slots: trList(awaited) })
      : tr('They wait no more for the slots {slots}.', { slots: trList(awaited) }))),
    ...line(worktrees, () => trCount('1 worktree is given back.', '{count} worktrees are given back.', worktrees)),
    ...line(invitations, () => withdrawnText(invitations)),
  ];
  return [...(lines.length === 0 ? [tr('They held nothing.')] : lines), ...line(ended.length, () => tr('{what} ended.', { what: trList(ended) }))];
};

/** Why a mail was not sent. @type {Readonly<Record<import('./project-gateway.js').NotSent, string>>} */
const UNSENT = Object.freeze({
  unknown_address: tr('nobody takes mail there'),
  refused: tr('the mail server refused it'),
  unavailable: tr('the mail server did not answer'),
});

/**
 * What became of the mail an invitation was to go by.
 * @param {'sent' | import('./project-gateway.js').NotSent} mail
 * @param {string} to
 */
export const mailText = (mail, to) => (mail === 'sent'
  ? tr('The mail was sent to {to}.', { to })
  : tr('The mail to {to} was not sent: {why}. Give them the link yourself.', { to, why: UNSENT[mail] }));
