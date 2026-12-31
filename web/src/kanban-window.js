// @ts-check
/**
 * The window of an item over the board: the item with what can be done with it, or, in its place, what a
 * run of it did.
 */

import { SendButton } from './connection-view.js';
import { columnName } from './kanban-columns.js';
import { useCloseBeside } from './kanban-beside.js';
import { pressSends } from './kanban-form-sending.js';
import { ItemBody } from './kanban-item-body.js';
import { Outside, Priority, Reference } from './kanban-parts.js';
import { RunPartView } from './kanban-session.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-parts.js').Children} Children */
/** @typedef {import('./kanban-item.js').Item} Item */

/**
 * @typedef {object} WindowProps
 * @property {import('./kanban-store.js').Kanban} kanban
 * @property {import('./kanban-state.js').KanbanState} state
 * @property {import('./kanban-state.js').Opened} opened
 * @property {import('./kanban-menu.js').MenuActions} actions
 * @property {import('./kanban-session.js').Desk} desk
 * @property {import('./kanban-card-parts.js').OpenMenu | null} menu
 * @property {(menu: import('./kanban-card-parts.js').OpenMenu | null) => void} setMenu
 * @property {() => Date} clock
 * @property {Date} now
 */

/**
 * Whether the person follows the item, and the press that changes it.
 * @param {{ kanban: import('./kanban-store.js').Kanban, item: Item }} props
 */
const Follow = ({ kanban, item: { id, ticket, following } }) => h(SendButton, {
  type: 'button',
  class: 'mini',
  title: following ? tr('What others do to it is in your News. Press to follow it no longer.') : tr('See in your News what others do to it.'),
  ...pressSends({ kanban, ask: following ? 'unfollow' : 'follow', subject: { id, label: ticket.label } }),
}, following ? tr('Following') : tr('Follow'));

/** What the window says when it has no item to show. */
const NOTHING = Object.freeze({
  reading: (/** @type {number} */ id) => h('p', { class: 'dim' }, tr('Reading #{id}…', { id })),
  shown: () => null,
  missing: (/** @type {number} */ id) => [
    h('h2', { tabIndex: -1 }, tr('There is no item #{id} here', { id })),
    h('p', {}, tr('It may belong to another project, or it was never created.')),
  ],
  failed: (/** @type {number} */ id) => [
    h('h2', { tabIndex: -1 }, tr('#{id} could not be read', { id })),
    h('p', {}, tr('The server did not answer. Close the window and open it again.')),
  ],
});

/**
 * The window. `Escape`, its close button and a press beside it close it. Its title takes the focus
 * when it first has something to say, and again when the window turns to a run and back; a later
 * read of the same item, or one that fails, leaves the focus where the person has it.
 * @param {WindowProps & { refusal: Children, notice: Children }} props
 */
export function ItemWindow(props) {
  const { kanban, state, opened, clock, now, notice } = props;
  const box = useRef(/** @type {HTMLDialogElement | null} */ (null));
  const { item, id, part } = opened;
  const card = kanban.card(id);
  const beside = useCloseBeside(kanban.close);

  // What is in the window is drawn once it is open: nothing in a closed one has a place to scroll to.
  const [isOpen, setOpen] = useState(false);
  useLayoutEffect(() => {
    const element = box.current;
    element?.showModal();
    setOpen(true);
    return () => element?.close();
  }, []);

  const reading = opened.status === 'reading';
  const empty = item === null;
  useLayoutEffect(() => {
    if (!reading) {
      box.current?.querySelector('h2')?.focus();
    }
  }, [isOpen, id, part?.run, part?.helper, reading, empty]);
  // A link that leads to another session can go with what it stood in.
  useLayoutEffect(() => {
    if (document.activeElement === document.body) {
      box.current?.querySelector('h2')?.focus();
    }
  }, [part?.session]);

  return h(
    'dialog',
    {
      ref: box,
      class: `sheet${part === null ? '' : ' sheet--session'}`,
      'aria-label': item === null ? tr('Item #{id}', { id }) : tr('Item {label}', { label: item.ticket.label }),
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
        h('button', { type: 'button', class: 'mini', onClick: () => props.actions.copyLink(id, part) }, tr('Copy link')),
        h('button', { type: 'button', class: 'x', 'aria-label': tr('Close'), onClick: kanban.close }, '×'),
      ),
    ),
    !isOpen ? null : item === null
      ? h('div', { class: 'notice-page' }, NOTHING[opened.status](id))
      : part === null
        ? h(ItemBody, { ...props, key: id, item, card })
        : h(RunPartView, { key: `${id} ${part.run}`, kanban, state, item, part, desk: props.desk, clock, now }),
    notice,
    state.said === '' ? null : h('div', { class: 'toast-region', role: 'status' }, state.said),
  );
}
