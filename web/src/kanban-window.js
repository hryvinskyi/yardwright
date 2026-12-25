// @ts-check
/**
 * The window of an item over the board: what it is and what can be done with it on the left, what
 * people say about it and its history on the right; or, in their place, what a run of it did.
 */

import { claimPage } from './kanban-card-work.js';
import { columnName } from './kanban-columns.js';
import { Comments } from './kanban-comments.js';
import { useDropZone } from './kanban-attach-view.js';
import { Files } from './kanban-files.js';
import { sendAtOnce } from './kanban-form-sending.js';
import { EditForm } from './kanban-item-forms.js';
import { CardMenu } from './kanban-menu.js';
import { nextSteps, recordsPulls } from './kanban-next-steps.js';
import { useCloseBeside } from './kanban-beside.js';
import { Anchor, AreaTag, Block, Hidden, Icon, Linked, Outside, Priority, Reference, When, Who, plural } from './kanban-parts.js';
import { Parent, Relations, Waits } from './kanban-relations-view.js';
import { Runs } from './kanban-run-view.js';
import { SessionView } from './kanban-session.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';

/** @typedef {import('./kanban-parts.js').Children} Children */
/** @typedef {import('./kanban-item.js').Item} Item */
/** @typedef {import('./kanban-cards.js').Card} Card */

/**
 * @typedef {object} WindowProps
 * @property {import('./kanban-store.js').Kanban} kanban
 * @property {import('./kanban-store.js').KanbanState} state
 * @property {import('./kanban-store.js').Opened} opened
 * @property {import('./kanban-menu.js').MenuActions} actions
 * @property {import('./kanban-card-parts.js').OpenMenu | null} menu
 * @property {(menu: import('./kanban-card-parts.js').OpenMenu | null) => void} setMenu
 * @property {() => Date} clock
 * @property {Date} now
 */

/** @param {{ name: string, children: Children }} props */
const Fact = ({ name, children }) => h('div', {}, h('dt', { class: 'label' }, name), h('dd', {}, children));

/**
 * What can be done with the item now: the likeliest step first, then everything else in the menus. The
 * first stands out unless it only undoes work: taking it back from QA, or stopping a run.
 * @param {WindowProps & { card: Card }} props
 */
function Steps({ kanban, card, actions, menu, setMenu }) {
  /** @param {import('./kanban-menu.js').MenuKind} kind */
  const menuButton = (kind) => (/** @type {MouseEvent} */ event) => {
    if (event.currentTarget instanceof HTMLElement) {
      setMenu(menu === null ? { id: card.id, row: '', kind, button: event.currentTarget } : null);
    }
  };
  return h(
    'div',
    { class: 'acts' },
    nextSteps(card).map((step, at) => ('request' in step
      ? h('button', {
        key: step.label,
        type: 'button',
        class: `btn${at === 0 && card.column !== 'qa' && step.request !== 'stop' ? ' btn--pri' : ''}`,
        onClick: () => kanban.ask(step.request, card.id, step.pick),
      }, step.label)
      : h(Anchor, { key: step.label, link: step.link, open: kanban.open, class: `btn${card.question ? ' btn--pri' : ''}`, children: step.label }))),
    h('button', { type: 'button', class: 'btn', 'aria-haspopup': 'menu', onClick: menuButton('moves') }, 'Move…'),
    h('button', {
      type: 'button',
      class: 'btn btn--icon',
      'aria-haspopup': 'menu',
      'aria-label': 'More actions',
      onClick: menuButton('actions'),
    }, h(Icon, { name: 'more' })),
    menu === null
      ? null
      : h(CardMenu, { card, kind: menu.kind, button: menu.button, actions, close: () => setMenu(null) }),
  );
}

/** @param {{ kanban: import('./kanban-store.js').Kanban, item: Item, card: Card | null, writable: boolean, now: Date }} props */
function Facts({ kanban, item, card, writable, now }) {
  const { holding } = item;
  return h(
    'dl',
    { class: 'item-facts' },
    h(Fact, { name: 'Stage', children: item.stage }),
    item.parent === null ? null : h(Fact, { name: 'Part of', children: h(Parent, { kanban, item, writable }) }),
    holding.kind === 'held'
      ? h(Fact, {
        name: 'Held by',
        children: [
          h(Who, { person: holding.holder }),
          h('a', { class: 'lnk faint', href: holding.href }, 'since ', h(When, { at: holding.since, now }), ' on ', h('span', { class: 'mono' }, holding.host)),
        ],
      })
      : null,
    h(Fact, {
      name: card?.claim === null || card === null ? 'Areas it will touch' : 'Areas',
      children: (card?.areas ?? item.areas).length === 0
        ? h('span', { class: 'faint' }, 'None named')
        : (card?.areas ?? item.areas).map((area) => h(AreaTag, { key: area.full, area })),
    }),
    item.details
      .filter((detail) => detail.value !== null && detail.label !== 'Priority')
      .map((detail) => h(Fact, { key: detail.label, name: detail.label, children: detail.value })),
    h(Fact, {
      name: 'Created by',
      children: [
        item.trackerAuthor === null ? h(Who, { person: item.createdBy }) : h('b', {}, item.trackerAuthor),
        h('span', { class: 'faint' }, h(When, { at: item.created, now })),
      ],
    }),
  );
}

/**
 * The pull requests of the item. Whoever works on it by hand records another here, and takes back one
 * that is still open.
 * @param {{ kanban: import('./kanban-store.js').Kanban, item: Item, records: boolean }} props
 */
const Pulls = ({ kanban, item: { id, pullRequests }, records }) => (pullRequests.length === 0
  ? null
  : h(Block, {
    title: 'Pull requests',
    action: records
      ? h('button', { type: 'button', class: 'mini', onClick: () => kanban.ask('record-pr', id) }, 'Record another…')
      : null,
    children: h('ul', { class: 'rowlist' }, pullRequests.map(({ pr, state, deployedTo }) => h(
      'li',
      { key: pr.title },
      h(Reference, { named: pr, open: kanban.open }),
      h('span', { class: `tag${state === 'open' ? ' tag--review' : ''}` }, state),
      deployedTo.length === 0 ? null : h('span', { class: 'r' }, `on ${deployedTo.join(', ')}`),
      records && state === 'open'
        ? h(
          'button',
          { type: 'button', class: 'mini r', onClick: () => kanban.ask('drop-pr', id, pr.title) },
          'Take back',
          h(Hidden, { children: ` ${pr.label}` }),
          '…',
        )
        : null,
    ))),
  }));

/** @param {{ item: Item, open: (id: number) => void }} props */
const Work = ({ item, open }) => [
  item.branches.length === 0
    ? null
    : h(Block, {
      title: 'Branches',
      children: h('ul', { class: 'rowlist' }, item.branches.map(({ branch, paths, truncated }) => h(
        'li',
        { key: branch.label },
        h('span', { class: 'br' }, h(Anchor, { link: branch.main, open, children: branch.label })),
        h('span', { class: 'r' }, `${plural(paths, 'file')}${truncated ? ' or more' : ''}`),
      ))),
    }),
  item.evidence.length === 0
    ? null
    : h(Block, {
      title: 'Evidence',
      children: item.evidence.map(({ by, head, cut }, at) => h(
        'div',
        { class: 'evidence', key: at },
        h(Who, { person: by }),
        h('pre', { class: 'mono' }, h(Linked, { text: head, open }), cut ? '…' : ''),
      )),
    }),
];

/** @param {{ item: Item, now: Date }} props */
const History = ({ item, now }) => (item.history.length === 0
  ? null
  : h(
    'details',
    { class: 'more-facts' },
    h('summary', {}, 'History'),
    h('ul', { class: 'story' }, item.history.map((entry, at) => h(
      'li',
      { key: `${entry.at.toISOString()} ${at}` },
      h('span', { class: 'faint' }, h(When, { at: entry.at, now })),
      h(
        'div',
        {},
        entry.who === null ? null : h('b', {}, `${entry.who.handle} `),
        entry.label,
        entry.reason === null ? null : h('span', { class: 'dim' }, `: ${entry.reason}`),
        entry.changes.map((change) => h(
          'p',
          { class: 'faint', key: change.field },
          `${change.field}: ${change.before} → ${change.after}`,
        )),
      ),
    ))),
    item.historyGoesOn ? h('a', { class: 'mini', href: `/ui/items/${item.id}` }, 'The whole history') : null,
  ));

/**
 * Whether the person follows the item, and the press that changes it.
 * @param {{ kanban: import('./kanban-store.js').Kanban, item: Item }} props
 */
const Follow = ({ kanban, item: { id, ticket, following } }) => h('button', {
  type: 'button',
  class: 'mini',
  title: following ? 'What others do to it is in your News. Press to follow it no longer.' : 'See in your News what others do to it.',
  onClick: () => sendAtOnce({ kanban, ask: following ? 'unfollow' : 'follow', subject: { id, label: ticket.label } }),
}, following ? 'Following' : 'Follow');

/** What the window says when it has no item to show. */
const NOTHING = Object.freeze({
  reading: (/** @type {number} */ id) => h('p', { class: 'dim' }, `Reading #${id}…`),
  shown: () => null,
  missing: (/** @type {number} */ id) => [
    h('h2', { tabIndex: -1 }, `There is no item #${id} here`),
    h('p', {}, 'It may belong to another project, or it was never created.'),
  ],
  failed: (/** @type {number} */ id) => [
    h('h2', { tabIndex: -1 }, `#${id} could not be read`),
    h('p', {}, 'The server did not answer. Close the window and open it again.'),
  ],
});

/** @param {WindowProps & { item: Item, card: Card | null, refusal: Children }} props */
function Body(props) {
  const { kanban, state, item, card, now, refusal } = props;
  const [editing, setEditing] = useState(() => kanban.draft('edit', item.id).length > 0);
  const edited = useRef(false);
  const editButton = useRef(/** @type {HTMLButtonElement | null} */ (null));
  const { board } = state;
  const writable = board?.writable === true;

  useLayoutEffect(() => {
    if (edited.current && !editing && document.activeElement === document.body) {
      editButton.current?.focus();
    }
    edited.current = editing;
  }, [editing]);

  const attaching = kanban.attachingTo(item.id);
  const { over, takes } = useDropZone(writable ? attaching : null);
  const open = item.holding.kind === 'held' || (card !== null && card.done === null);
  return h(
    'div',
    { class: 'sheet__body' },
    h(
      'div',
      { class: `sheet__main${over ? ' is-over' : ''}`, ...takes },
      h('h2', { class: 'item-title', tabIndex: -1 }, h(Linked, { text: item.title, open: kanban.open })),
      writable && card !== null && card.done === null ? h(Steps, { ...props, card }) : null,
      refusal,
      card?.closedInTracker === true
        ? h('div', { class: 'callout' }, h('p', {}, h('b', {}, 'The tracker closed it, and a claim still holds it. '), h('a', { class: 'mini', href: claimPage(card).href }, 'See the claim')))
        : null,
      h(Facts, { kanban, item, card, writable, now }),
      h(Runs, { kanban, item, card, control: state.control, writable, now }),
      h(Waits, { kanban, item, card, writable, now }),
      editing && board !== null
        ? h(EditForm, { kanban, board, item, close: () => setEditing(false) })
        : h(Block, {
          title: 'Description',
          action: writable && open
            ? h('button', { ref: editButton, type: 'button', class: 'mini', onClick: () => setEditing(true) }, 'Edit')
            : null,
          children: h('p', { class: 'prose' }, item.summary === null ? 'Nobody described it yet.' : h(Linked, { text: item.summary, open: kanban.open })),
        }),
      h(Files, { kanban, item, attaching, writable, now }),
      h(Relations, { kanban, item, writable, open }),
      h(Pulls, { kanban, item, records: writable && card !== null && recordsPulls(card) }),
      h(Work, { item, open: kanban.open }),
    ),
    h(
      'div',
      { class: 'sheet__side' },
      board === null ? null : h(Comments, { kanban, board, item, now }),
      h(History, { item, now }),
    ),
  );
}

/**
 * The window. `Escape`, its close button and a press beside it close it. Its title takes the focus
 * when it first has something to say, and again when the window turns to a run and back; a later
 * read of the same item, or one that fails, leaves the focus where the person has it.
 * @param {WindowProps & { refusal: Children, notice: Children }} props
 */
export function ItemWindow(props) {
  const { kanban, state, opened, clock, now, notice } = props;
  const box = useRef(/** @type {HTMLDialogElement | null} */ (null));
  const { item, id, session } = opened;
  const card = kanban.card(id);
  const beside = useCloseBeside(kanban.close);

  useLayoutEffect(() => {
    const element = box.current;
    element?.showModal();
    return () => element?.close();
  }, []);

  const reading = opened.status === 'reading';
  const empty = item === null;
  useLayoutEffect(() => {
    if (!reading) {
      box.current?.querySelector('h2')?.focus();
    }
  }, [id, session?.run, session?.helper, reading, empty]);

  return h(
    'dialog',
    {
      ref: box,
      class: `sheet${session === null ? '' : ' sheet--session'}`,
      'aria-label': item === null ? `Item #${id}` : `Item ${item.ticket.label}`,
      onCancel: (/** @type {Event} */ event) => {
        event.preventDefault();
        kanban.close();
      },
      ...beside,
    },
    h(
      'header',
      { class: 'sheet__top' },
      item === null ? h('span', { class: 'ref' }, `#${id}`) : h(Reference, { named: item.ticket, open: kanban.open }),
      item === null ? null : h(Priority, { priority: item.fields.priority }),
      card === null ? null : h('span', { class: 'tag' }, columnName(card.column)),
      item?.published !== null && item?.published !== undefined && item.ticket.out === null && item.published.out !== null
        ? h(Outside, { out: item.published.out, title: item.published.title })
        : null,
      h(
        'span',
        { class: 'r' },
        item === null || state.board?.writable !== true ? null : h(Follow, { kanban, item }),
        h('button', { type: 'button', class: 'mini', onClick: () => props.actions.copyLink(id, session) }, 'Copy link'),
        h('button', { type: 'button', class: 'x', 'aria-label': 'Close', onClick: kanban.close }, '×'),
      ),
    ),
    item === null
      ? h('div', { class: 'notice-page' }, NOTHING[opened.status](id))
      : session === null
        ? h(Body, { ...props, key: id, item, card })
        : h(SessionView, { key: `${id} ${session.run}`, kanban, state, item, session, clock, now }),
    notice,
    state.said === '' ? null : h('div', { class: 'toast-region', role: 'status' }, state.said),
  );
}
