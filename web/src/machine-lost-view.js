// @ts-check
/** What a person does when a computer of theirs that yw is signed in on was lost or stolen. */

import { newToken } from './account.js';
import { ToRun } from './kanban-claim-agents.js';
import { h } from './preact.js';
import { Opened } from './settings-opened.js';
import { tr } from './translate.js';

/**
 * How an admin makes a token for themself. It is not handed to `yw login` at once: every machine that is left needs it.
 * @param {import('./account.js').Account} account
 */
const ownToken = ({ handle }) => ({
  words: tr('Make it on a computer you still have, in a checkout of this project. The command shows it once, so copy it:'),
  command: `yw admin token rotate ${handle}`,
});

/** The command of whoever runs the server, for a project whose admins cannot sign in. @param {import('./account.js').Account} account */
const operators = ({ project, handle }) => `yw-server admin token rotate ${project} ${handle}`;

/** @param {{ account: import('./account.js').Account, close: () => void }} props */
const Lost = ({ account, close }) => [
  h('p', { key: 'one' }, tr('All your machines have one token for this project, so one of them is cut off by a new token for you. The old one works nowhere from then on.')),
  account.role === 'admin'
    ? h('p', { key: 'how' }, h(ToRun, { remedy: ownToken(account) }))
    : h('p', { key: 'how' }, tr('An admin makes it, on the page of the project or in a terminal.'), h(ToRun, { remedy: newToken(account) })),
  h('p', { key: 'operator', class: 'hint' }, account.role === 'admin' ? [tr('Another admin can make it too, on the page of the project.'), ' '] : null, h(ToRun, { remedy: { words: tr('When no admin can, whoever runs the server does:'), command: operators(account) } })),
  h('p', { key: 'then' }, tr('Then:')),
  h(
    'ul',
    { key: 'list', class: 'settings__goes' },
    h('li', {}, tr('Every other project that the lost computer was signed in to, on this server or another, has a token of its own. You do the same there.')),
    h('li', {}, tr('You sign in again with the new token, here and on each machine you still have.')),
    h('li', {}, tr('You link your notification channels again.')),
    h('li', {}, tr('What you asked of your machines and has not begun is forgotten.')),
    account.role === 'admin' ? h('li', {}, tr('The invitations you made that nobody used yet are withdrawn.')) : null,
    h('li', {}, tr('What stands on the lost computer stays there: code, settings and the sign-ins of other programs. Cut those off where they were made, GitHub first.')),
  ),
  h('div', { key: 'acts', class: 'acts' }, h('button', { type: 'button', class: 'btn', onClick: close }, tr('Close'))),
];

/** @param {{ account: import('./account.js').Account }} props */
export const LostMachine = ({ account }) => h(Opened, {
  button: tr('A computer was lost or stolen…'),
  name: tr('A computer was lost or stolen'),
  shown: (close) => h(Lost, { account, close }),
});
