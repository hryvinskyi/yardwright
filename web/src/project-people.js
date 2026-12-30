// @ts-check
/**
 * The part of the project's page with those who are in it: its people with their roles, and the
 * integrations. An admin has a menu on the row of each, and what it leads to is asked in a dialog first.
 * What comes of a dialog stands over the list, which may not have the row any more it was opened from.
 */

import { dayText } from './clock-text.js';
import { MoreMenu } from './more-menu.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { AddIntegration, ChangeRole, NewToken, Remove } from './project-member-dialogs.js';
import { releasedLines } from './project-words.js';
import { SaidLines } from './said-lines.js';
import { Part } from './settings-part.js';
import { ShownOnce } from './shown-once.js';
import { tr, trWith } from './translate.js';

/** @typedef {import('./preact.js').ComponentChildren} Children */
/** @typedef {import('./project-desk.js').ProjectDesk} ProjectDesk */
/** @typedef {import('./project-gateway.js').Person} Person */
/** @typedef {import('./project-gateway.js').Integration} Integration */
/** @typedef {import('./project-gateway.js').Project} Project */

/** Where a person reads who they are for the project, and how they get a token of their own. */
const YOU = '/ui/settings#settings-you';

/** Where the focus goes when the row it was on is gone. */
const ADD_ID = 'project-add-integration';

const PEOPLE = Object.freeze({ id: 'project-people', title: tr('People'), says: tr('Who works in this project. Everybody in it sees this list.') });

/** The id of the title over the integrations. */
const INTEGRATIONS_ID = 'project-integrations';

/** Where a token goes, by whose it is. */
const TOKEN_GOES = Object.freeze({
  person: h('p', {}, trWith('Give it to them through a password manager, not in a chat or a mail. In a checkout of this project they run {command} and paste it.', {
    command: h('span', { class: 'mono run__command' }, 'yw login'),
  })),
  integration: h('p', {}, trWith('Keep it where the program reads its secrets. A program that calls {yw} is given it in {variable}.', {
    yw: h('span', { class: 'mono' }, 'yw'),
    variable: h('span', { class: 'mono' }, 'YW_TOKEN'),
  })),
});

/**
 * What a member left, until the person has read it.
 * @param {{ handle: string, removed: import('./project-gateway.js').Removed, close: () => void }} props
 */
function Left({ handle, removed, close }) {
  const read = useRef(/** @type {HTMLButtonElement | null} */ (null));
  useLayoutEffect(() => read.current?.focus(), []);
  const title = tr('{handle} is removed', { handle });
  return h(
    'div',
    { class: 'settings__one', role: 'group', 'aria-label': title },
    h('h3', {}, title),
    h(SaidLines, { lines: releasedLines(removed) }),
    h('div', { class: 'acts' }, h('button', { type: 'button', class: 'btn btn--small', ref: read, onClick: close }, tr('Close'))),
  );
}

/**
 * What stands over the list: a question about somebody, or a token that is shown once.
 * @typedef {{ act: 'role', one: Person }
 *   | { act: 'token' | 'remove', one: Person | Integration }
 *   | { act: 'add' }
 *   | { act: 'issued', handle: string, whose: keyof typeof TOKEN_GOES, token: string }} Open
 */

/** What a row says of anybody. @param {{ one: Person | Integration, tags: readonly string[], more: readonly string[], menu: Children }} props */
const Row = ({ one, tags, more, menu }) => [
  h(
    'span',
    { class: 'present__who' },
    h('b', {}, one.name),
    h('span', { class: 'ref' }, one.handle),
    tags.map((tag) => h('span', { class: 'tag', key: tag }, tag)),
  ),
  h('span', { class: 'r' }, [...more, tr('since {day}', { day: dayText(one.since) })].join(' · ')),
  menu,
];

/**
 * @param {{
 *   desk: ProjectDesk,
 *   project: Project,
 *   me: string,
 *   mayChange: boolean,
 *   copy: import('./secret-text.js').Copy | null,
 * }} props `me` is the viewer's handle
 */
export function People({ desk, project: { people, integrations }, me, mayChange, copy }) {
  const [open, setOpen] = useState(/** @type {Open | null} */ (null));
  const [left, setLeft] = useState(/** @type {{ handle: string, removed: import('./project-gateway.js').Removed } | null} */ (null));
  const close = () => setOpen(null);

  /** What can be done to anybody but oneself. @param {Person | Integration} one @returns {import('./menu.js').Entry[]} */
  const others = (one) => [
    { label: tr('New token…'), run: () => setOpen({ act: 'token', one }) },
    { label: tr('Remove…'), run: () => setOpen({ act: 'remove', one }) },
  ];
  /** @param {Person | Integration} one @param {readonly import('./menu.js').Entry[]} entries */
  const menu = (one, entries) => h(MoreMenu, { label: tr('What to do with {handle}', { handle: one.handle }), entries: mayChange ? entries : [] });

  /** @param {Open} open */
  const dialog = (open) => {
    switch (open.act) {
      case 'role':
        return h(ChangeRole, { desk, one: open.one, isOwn: open.one.handle === me, close });
      case 'token':
        return h(NewToken, {
          desk,
          one: open.one,
          onIssued: (token) => setOpen({ act: 'issued', handle: open.one.handle, whose: 'role' in open.one ? 'person' : 'integration', token }),
          close,
        });
      case 'remove':
        return h(Remove, {
          desk,
          one: open.one,
          onRemoved: (removed) => {
            setLeft({ handle: open.one.handle, removed });
            close();
          },
          close,
        });
      case 'add':
        return h(AddIntegration, { desk, onIssued: (handle, token) => setOpen({ act: 'issued', handle, whose: 'integration', token }), close });
      default:
        return h(ShownOnce, { title: tr('The token of {handle}', { handle: open.handle }), secret: open.token, copy, close, children: TOKEN_GOES[open.whose] });
    }
  };

  return h(
    Part,
    PEOPLE,
    left === null ? null : h(Left, {
      key: 'left',
      ...left,
      close: () => {
        setLeft(null);
        document.getElementById(ADD_ID)?.focus();
      },
    }),
    h('ul', { class: 'rowlist present', key: 'people', 'aria-labelledby': PEOPLE.id }, people.map((one) => h('li', { key: one.handle }, h(Row, {
      one,
      tags: [...(one.role === 'admin' ? [tr('Admin')] : []), ...(one.handle === me ? [tr('You')] : [])],
      more: one.login === null ? [] : [one.login],
      menu: menu(one, [
        { label: one.role === 'admin' ? tr('Make a member…') : tr('Make an admin…'), run: () => setOpen({ act: 'role', one }) },
        ...(one.handle === me ? [] : others(one)),
      ]),
    })))),
    mayChange ? h('p', { class: 'hint', key: 'own' }, trWith('Your own token is renewed elsewhere: {you} in the settings says how.', { you: h('a', { class: 'lnk', href: YOU }, tr('You')) })) : null,
    integrations.length === 0 && !mayChange ? null : h('h3', { key: 'title', id: INTEGRATIONS_ID }, tr('Integrations')),
    integrations.length === 0
      ? (mayChange ? h('p', { class: 'hint', key: 'none' }, tr('None. An integration is a program that brings items in from another tracker.')) : null)
      : h('ul', { class: 'rowlist present', key: 'integrations', 'aria-labelledby': INTEGRATIONS_ID }, integrations.map((one) => h('li', { key: one.handle }, h(Row, { one, tags: [], more: [], menu: menu(one, others(one)) })))),
    mayChange ? h('button', { type: 'button', class: 'btn', id: ADD_ID, key: 'add', onClick: () => setOpen({ act: 'add' }) }, tr('Add an integration…')) : null,
    open === null ? null : dialog(open),
  );
}
