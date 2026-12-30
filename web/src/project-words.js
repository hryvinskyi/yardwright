// @ts-check
/**
 * What the page of the project says of its people: whom to ask, what a member holds, what they left, and
 * what became of an invitation's mail; and what goes with the project once it is deleted.
 */

import { plural } from './amount-text.js';

/** @typedef {import('./project-gateway.js').Person} Person */

/** `a`, `a and b`, `a, b and c`. @param {readonly string[]} all @param {'and' | 'or'} [last] */
const listed = (all, last = 'and') => (all.length < 2 ? all.join('') : `${all.slice(0, -1).join(', ')} ${last} ${all.at(-1)}`);

/** How a person is called: by their name, with the handle others write to. @param {{ name: string, handle: string }} person */
export const calledText = ({ name, handle }) => (name === handle ? handle : `${name} (${handle})`);

/** The admins, for those who have to ask one of them. @param {readonly Person[]} people */
export const adminsText = (people) => listed(people.filter(({ role }) => role === 'admin').map(calledText), 'or');

/** A line where there is something to tell. @param {number} n @param {() => string} line */
const line = (n, line) => (n === 0 ? [] : [line()]);

/** @param {readonly string[]} slots */
const slotsText = (slots) => `the ${slots.length === 1 ? 'slot' : 'slots'} ${listed(slots)}`;

/** @param {number} invitations */
const withdrawnText = (invitations) => `${plural(invitations, 'invitation')} they made ${invitations === 1 ? 'is' : 'are'} withdrawn.`;

/**
 * What a member holds, each with what becomes of it once they are removed.
 * @param {import('./project-gateway.js').Holdings} holdings
 * @returns {readonly string[]}
 */
export const heldLines = ({ items, slots, worktrees, runsAtWork, savedTexts, invitations }) => {
  const lines = [
    ...line(items, () => `${plural(items, 'item')} they hold ${items === 1 ? 'becomes' : 'become'} free.`),
    ...line(slots.length, () => `They leave ${slotsText(slots)}.`),
    ...line(worktrees, () => `${plural(worktrees, 'worktree')} they hold ${worktrees === 1 ? 'is' : 'are'} given back.`),
    ...line(runsAtWork, () => (runsAtWork === 1 ? '1 run of theirs stops at its next request.' : `${runsAtWork} runs of theirs stop at their next request.`)),
    ...line(savedTexts, () => `${plural(savedTexts, 'text')} they saved ${savedTexts === 1 ? 'is' : 'are'} deleted.`),
    ...line(invitations, () => withdrawnText(invitations)),
  ];
  return lines.length === 0 ? ['They hold nothing now.'] : lines;
};

/**
 * What goes with the project once it is deleted, and what does not happen any more until then.
 * @param {import('./project-gateway.js').Stake} stake
 * @returns {readonly string[]}
 */
export const stakeLines = ({ people, items, runsAtWork, unsentWrites }) => [
  people === 1 ? 'You lose it, and your tokens for it stop working.' : `${people} people lose it, and their tokens for it stop working.`,
  ...line(items, () => `${plural(items, 'item')} ${items === 1 ? 'goes' : 'go'}, with all that was written and done for ${items === 1 ? 'it' : 'them'}.`),
  ...line(runsAtWork, () => (runsAtWork === 1
    ? '1 run is at work. Stop it first, or it stops by itself and what it did stays on its machine.'
    : `${runsAtWork} runs are at work. Stop them first, or they stop by themselves and what they did stays on their machines.`)),
  ...line(unsentWrites, () => (unsentWrites === 1
    ? '1 change waits to be written to your tracker. It waits until somebody keeps the project.'
    : `${unsentWrites} changes wait to be written to your tracker. They wait until somebody keeps the project.`)),
];

/**
 * What a member left who was removed. It can be more or less than they held when it was asked for.
 * @param {import('./project-gateway.js').Removed} removed
 * @returns {readonly string[]}
 */
export const releasedLines = ({ items, slots: { held, waited, offered }, worktrees, tokens, sessions, invitations }) => {
  const awaited = [...waited, ...offered];
  const ended = [
    ...line(tokens, () => plural(tokens, 'token')),
    ...line(sessions, () => plural(sessions, 'browser session')),
  ];
  const lines = [
    ...items.map(({ label, title }) => `Free now: ${label} ${title}.`),
    ...line(held.length, () => `They left ${slotsText(held)}.`),
    ...line(awaited.length, () => `They wait no more for ${slotsText(awaited)}.`),
    ...line(worktrees, () => `${plural(worktrees, 'worktree')} ${worktrees === 1 ? 'is' : 'are'} given back.`),
    ...line(invitations, () => withdrawnText(invitations)),
  ];
  return [...(lines.length === 0 ? ['They held nothing.'] : lines), ...line(ended.length, () => `${listed(ended)} ended.`)];
};

/** Why a mail was not sent. @type {Readonly<Record<import('./project-gateway.js').NotSent, string>>} */
const UNSENT = Object.freeze({
  unknown_address: 'nobody takes mail there',
  refused: 'the mail server refused it',
  unavailable: 'the mail server did not answer',
});

/**
 * What became of the mail an invitation was to go by.
 * @param {'sent' | import('./project-gateway.js').NotSent} mail
 * @param {string} to
 */
export const mailText = (mail, to) => (mail === 'sent'
  ? `The mail was sent to ${to}.`
  : `The mail to ${to} was not sent: ${UNSENT[mail]}. Give them the link yourself.`);
