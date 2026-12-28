// @ts-check
/** A row that names another item in the window of one, and the small buttons in such a row. */

import { Reference } from './kanban-parts.js';
import { h } from './preact.js';

/** @typedef {import('./kanban-parts.js').Children} Children */

/** @param {{ children: Children, onClick: () => void }} props */
export const Mini = ({ children, onClick }) => h('button', { type: 'button', class: 'mini', onClick }, children);

/**
 * Another item: its name, which opens its window, its title and where it stands.
 * @param {{ item: import('./kanban-item.js').Related, kanban: import('./kanban-store.js').Kanban, children?: Children }} props
 */
export const RelatedRow = ({ item: { id, ticket, title, state, finished }, kanban, children }) => h(
  'li',
  { class: finished ? 'row--over' : undefined, 'data-related': id },
  h(Reference, { named: ticket, open: kanban.open }),
  h('span', { class: 'row__name' }, title),
  h('span', { class: 'r' }, state, children),
);
