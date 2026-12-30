// @ts-check
/**
 * Who the person is for the project, as the page of the settings tells its script: the rows they read,
 * and how they get a new token. Nothing of it is changed in the browser.
 */

import { dayText } from './clock-text.js';
import { ContractError, instant } from './shape.js';
import { tr, trOf } from './translate.js';
import { required } from './view-config.js';

/** What a person may be in a project, by the server's word for it. */
const ROLES = Object.freeze({ admin: tr('Admin'), member: tr('Member') });

/**
 * @typedef {object} Account
 * @property {string} name
 * @property {string} handle
 * @property {keyof typeof ROLES} role
 * @property {string} project
 * @property {string | null} github their GitHub login, where the project knows one
 * @property {Date} since when they joined
 */

/** @param {string} role @returns {Account['role']} */
const roleOf = (role) => {
  if (role !== 'admin' && role !== 'member') {
    throw new ContractError('dataset.role', 'the role of a person');
  }
  return role;
};

/**
 * What the page says of the person.
 * @param {import('./view-config.js').DataAttributes} data the attributes of the page's element
 * @returns {Account}
 * @throws {ContractError} when one is missing or not known
 */
export const accountOf = (data) => ({
  name: required(data, 'name'),
  handle: required(data, 'handle'),
  role: roleOf(required(data, 'role')),
  project: required(data, 'project'),
  github: data.github ?? null,
  since: instant(required(data, 'since'), 'dataset.since'),
});

/** @param {Account} account @returns {{ label: string, value: string }[]} */
export const accountRows = ({ name, handle, role, project, github, since }) => [
  { label: trOf('a person', 'Name'), value: name },
  { label: tr('Handle'), value: handle },
  { label: tr('Role'), value: ROLES[role] },
  { label: tr('Project'), value: project },
  ...(github === null ? [] : [{ label: tr('GitHub login'), value: github }]),
  { label: tr('Member since'), value: dayText(since) },
];

/**
 * How the person gets a new token: an admin alone can make one.
 * @param {Account} account
 * @returns {import('./kanban-start.js').Remedy}
 */
export const newToken = ({ handle, role }) => (role === 'admin'
  ? { words: tr('To get a new token, run in a checkout of this project:'), command: `yw admin token rotate ${handle} | yw login` }
  : { words: tr('To get a new token, ask an admin to run in a checkout of this project:'), command: `yw admin token rotate ${handle}` });
