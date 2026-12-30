// @ts-check
/**
 * What the page of the project reads through the server's door: the project with its people, what a member
 * holds, and what the answers to its changes say. An answer of another shape is a `ContractError`.
 */

import { COLOURS } from './kanban-labels.js';
import { count, flag, id, instant, list, nullable, oneOf, record, text } from './shape.js';

/** @typedef {typeof COLOURS[number]} Colour */

/** How the project looks: its colour, and the name it is shown by, where it has one beside its slug. @typedef {{ name: string | null, colour: Colour }} Look */

/** What a person may be in a project. @typedef {'admin' | 'member'} Role */

/**
 * Somebody in the project, with the login they have at the forge, where it is known.
 * @typedef {{ handle: string, name: string, login: string | null, role: Role, since: Date }} Person
 */

/** A program that uses the project under a name of its own. @typedef {{ handle: string, name: string, since: Date }} Integration */

/**
 * @typedef {object} Project
 * @property {string} slug the name the commands and the addresses know it by
 * @property {Look} look
 * @property {boolean} administers whether the viewer is an admin of it
 * @property {boolean} isClosed whether it can only be read, as one that moved away or is to be deleted
 * @property {readonly Person[]} people
 * @property {readonly Integration[]} integrations
 */

/**
 * What a member holds: how many items, the slots by name, how many worktrees, runs at work, saved texts
 * and open invitations.
 * @typedef {{ items: number, slots: readonly string[], worktrees: number, runsAtWork: number, savedTexts: number, invitations: number }} Holdings
 */

/** An item as an answer names it. @typedef {{ id: number, label: string, title: string }} NamedItem */

/**
 * What a member left who was removed.
 * @typedef {object} Removed
 * @property {readonly NamedItem[]} items
 * @property {{ held: readonly string[], waited: readonly string[], offered: readonly string[] }} slots those they held, waited
 *   for and were offered
 * @property {number} worktrees
 * @property {number} tokens
 * @property {number} sessions
 */

const names = list(text);

/** @type {import('./shape.js').Parse<Look>} */
export const look = (value, path) => {
  const raw = record(value, path);
  return { name: nullable(text)(raw.name, `${path}.name`), colour: oneOf(COLOURS)(raw.colour, `${path}.colour`) };
};

/** @type {import('./shape.js').Parse<Integration>} */
const integration = (value, path) => {
  const raw = record(value, path);
  return {
    handle: text(raw.handle, `${path}.handle`),
    name: text(raw.display_name, `${path}.display_name`),
    since: instant(raw.since, `${path}.since`),
  };
};

/** @type {import('./shape.js').Parse<Person>} */
const person = (value, path) => {
  const raw = record(value, path);
  return {
    ...integration(value, path),
    login: nullable(text)(raw.external_login, `${path}.external_login`),
    role: oneOf(/** @type {const} */ (['admin', 'member']))(raw.role, `${path}.role`),
  };
};

/** @param {unknown} body @returns {Project} */
export const parseProject = (body) => {
  const raw = record(body, 'project');
  return {
    slug: text(raw.slug, 'project.slug'),
    look: look(raw, 'project'),
    administers: flag(record(raw.may, 'project.may').administer, 'project.may.administer'),
    isClosed: nullable(record)(raw.closed, 'project.closed') !== null,
    people: list(person)(raw.members, 'project.members'),
    integrations: list(integration)(raw.integrations, 'project.integrations'),
  };
};

/** @param {unknown} body @returns {Holdings} */
export const parseHoldings = (body) => {
  const raw = record(body, 'holdings');
  return {
    items: count(raw.items, 'holdings.items'),
    slots: names(raw.slots, 'holdings.slots'),
    worktrees: count(raw.worktrees, 'holdings.worktrees'),
    runsAtWork: count(raw.runs_at_work, 'holdings.runs_at_work'),
    savedTexts: count(raw.saved_texts, 'holdings.saved_texts'),
    invitations: count(raw.invitations, 'holdings.invitations'),
  };
};

/** @type {import('./shape.js').Parse<NamedItem>} */
const namedItem = (value, path) => {
  const raw = record(value, path);
  const number = id(raw.id, `${path}.id`);
  return {
    id: number,
    label: nullable(text)(raw.ref, `${path}.ref`) ?? `#${number}`,
    title: text(raw.title, `${path}.title`),
  };
};

/** @param {unknown} body @returns {Removed} */
export const parseRemoved = (body) => {
  const raw = record(body, 'removed');
  const slots = record(raw.slots, 'removed.slots');
  return {
    items: list(namedItem)(raw.released, 'removed.released'),
    slots: {
      held: names(slots.held, 'removed.slots.held'),
      waited: names(slots.waited, 'removed.slots.waited'),
      offered: names(slots.offered, 'removed.slots.offered'),
    },
    worktrees: count(raw.worktrees, 'removed.worktrees'),
    tokens: count(raw.tokens_revoked, 'removed.tokens_revoked'),
    sessions: count(raw.ui_sessions_ended, 'removed.ui_sessions_ended'),
  };
};

/** The token an answer issues. @param {unknown} body */
export const parseToken = (body) => text(record(body, 'issued').token, 'issued.token');

/** The path of a member, for what is asked of one. @param {string} handle */
export const memberPath = (handle) => `/project/members/${encodeURIComponent(handle)}`;

/** @typedef {ReturnType<typeof projectGateway>} ProjectGateway */

/** @param {import('./server-door.js').Door} door */
export const projectGateway = ({ read, send }) => ({
  project: (/** @type {AbortSignal} */ signal) => read('/project', parseProject, signal),

  /** What a member holds. @param {string} handle @param {AbortSignal} signal */
  holdings: (handle, signal) => read(`${memberPath(handle)}/holdings`, parseHoldings, signal),

  send,
});
