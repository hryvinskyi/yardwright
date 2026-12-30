// @ts-check
/** What the page of the agents says while it has nobody to show, and how an agent starts. */

import { h } from './preact.js';

/** @param {{ title?: string, children?: import('./kanban-parts.js').Children }} props `children` stand below the way to start one */
export const Nobody = ({ title = 'Nobody works here yet', children = null }) => h(
  'div',
  { class: 'agents__none' },
  h('h2', {}, title),
  h('p', { class: 'dim' }, 'Claim a ready item on the board and choose “My agents”. An agent named after the item takes a desk and starts.'),
  h('a', { class: 'btn', href: '/ui/kanban' }, 'To the board'),
  h('p', { class: 'faint' }, 'In a terminal: ', h('span', { class: 'mono' }, 'yw run start')),
  h('p', {}, h('a', { class: 'lnk lnk--help', href: '/ui/help/runs' }, 'How a run starts')),
  children,
);
