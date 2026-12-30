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
 * @property {boolean} makesProjects whether the viewer may make another project on this server
 * @property {boolean} isClosed whether it can only be read, as one that moved away or is to be deleted
 * @property {readonly Person[]} people
 * @property {readonly Integration[]} integrations
 * @property {boolean} sendsMail whether the server can mail an invitation
 * @property {readonly Invitation[]} invitations those somebody can join with now; none are told to anybody but an admin
 */

/**
 * An invitation that somebody can join with. `by` is the admin who made it, and `mailedTo` the address
 * its link went to, where it went by mail.
 * @typedef {{ id: number, role: Role, by: string, until: Date, mailedTo: string | null }} Invitation
 */

/** Why a mail was not sent. @typedef {typeof NOT_SENT[number]} NotSent */

/**
 * An invitation just made: the secret of its link, which no other answer has, and what became of the
 * mail, where one was asked for.
 * @typedef {{ invitation: Invitation, secret: string, mail: 'sent' | NotSent | null }} Invited
 */

/**
 * What a member holds: how many items, the slots by name, how many worktrees, runs at work, saved texts
 * and open invitations.
 * @typedef {{ items: number, slots: readonly string[], worktrees: number, runsAtWork: number, savedTexts: number, invitations: number }} Holdings
 */

/**
 * What goes with the project once it is deleted, in numbers, and for how many days it can still be kept.
 * @typedef {{ people: number, items: number, runsAtWork: number, unsentWrites: number, days: number }} Stake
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
 * @property {number} invitations those of theirs that were withdrawn
 */

const names = list(text);

const NOT_SENT = /** @type {const} */ (['unknown_address', 'refused', 'unavailable']);

/** @type {import('./shape.js').Parse<Role>} */
export const role = oneOf(/** @type {const} */ (['admin', 'member']));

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
    role: role(raw.role, `${path}.role`),
  };
};

/**
 * An invitation as the server lists it, with where it stands: `open` while somebody can join with it.
 * @type {import('./shape.js').Parse<Invitation & { state: string, usedBy: string | null }>}
 */
const invitation = (value, path) => {
  const raw = record(value, path);
  return {
    id: id(raw.id, `${path}.id`),
    role: role(raw.role, `${path}.role`),
    by: text(raw.by, `${path}.by`),
    until: instant(raw.expires_at, `${path}.expires_at`),
    mailedTo: nullable(text)(raw.mailed_to, `${path}.mailed_to`),
    state: text(raw.state, `${path}.state`),
    usedBy: nullable(text)(raw.used_by, `${path}.used_by`),
  };
};

/** @param {unknown} body @returns {Project} */
export const parseProject = (body) => {
  const raw = record(body, 'project');
  const may = record(raw.may, 'project.may');
  const invitations = nullable(list(invitation))(raw.invitations, 'project.invitations') ?? [];
  return {
    slug: text(raw.slug, 'project.slug'),
    look: look(raw, 'project'),
    administers: flag(may.administer, 'project.may.administer'),
    makesProjects: flag(may.make_projects, 'project.may.make_projects'),
    isClosed: nullable(record)(raw.closed, 'project.closed') !== null,
    people: list(person)(raw.members, 'project.members'),
    integrations: list(integration)(raw.integrations, 'project.integrations'),
    sendsMail: flag(raw.has_mail, 'project.has_mail'),
    invitations: invitations.filter(({ state }) => state === 'open'),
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

/** @param {unknown} body @returns {Stake} */
export const parseStake = (body) => {
  const raw = record(body, 'stake');
  return {
    people: count(raw.people, 'stake.people'),
    items: count(raw.items, 'stake.items'),
    runsAtWork: count(raw.runs_at_work, 'stake.runs_at_work'),
    unsentWrites: count(raw.unsent_writes, 'stake.unsent_writes'),
    days: count(raw.days, 'stake.days'),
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
    invitations: count(raw.invitations_withdrawn, 'removed.invitations_withdrawn'),
  };
};

/** @param {unknown} body @returns {Invited} */
export const parseInvited = (body) => {
  const raw = record(body, 'invited');
  return {
    invitation: invitation(raw.invitation, 'invited.invitation'),
    secret: text(raw.secret, 'invited.secret'),
    mail: raw.mail === 'sent' ? 'sent' : nullable((mail, path) => oneOf(NOT_SENT)(record(mail, path).not_sent, `${path}.not_sent`))(raw.mail, 'invited.mail'),
  };
};

/**
 * Who joined with an invitation that was to be withdrawn; `null` when nobody did.
 * @param {unknown} body
 */
export const parseWithdrawn = (body) => invitation(record(body, 'withdrawn').invitation, 'withdrawn.invitation').usedBy;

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

  /** What goes with the project once it is deleted. @param {AbortSignal} signal */
  stake: (signal) => read('/project/ending', parseStake, signal),

  send,
});
