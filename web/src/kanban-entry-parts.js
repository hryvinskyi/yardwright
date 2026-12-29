// @ts-check
/** The pieces that entries of a session of any kind are drawn from. */

import { sizeText } from './amount-text.js';
import { Anchor, When } from './kanban-parts.js';
import { h } from './preact.js';

/** @typedef {import('./kanban-parts.js').Children} Children */

/** What is said where a part of a text is missing. @param {number} bytes */
export const cutText = (bytes) => `… ${sizeText(bytes)} left out …`;

/** @param {{ at: Date, now: Date }} props */
export const At = ({ at, now }) => h('span', { class: 'entry__at' }, h(When, { at, now }));

/** @param {{ name: string, at: Date, now: Date, class?: string, children: Children }} props */
export const Box = ({ name, at, now, class: kind = '', children }) => h(
  'div',
  { class: `entry entry--box ${kind}` },
  h('div', { class: 'entry__head' }, h('b', {}, name), h(At, { at, now })),
  children,
);

/**
 * Where the names of files lead.
 * @typedef {object} FileWays
 * @property {(path: string) => import('./kanban-references.js').Link | null} linkToFile all the run changed in a file
 * @property {import('./kanban-parts.js').Open} open
 */

/**
 * The name of a file, which leads to all the run changed in it where the run told of its changes.
 * @param {{ path: string, drawing: FileWays }} props
 */
export function FileName({ path, drawing: { linkToFile, open } }) {
  const link = linkToFile(path);
  return link === null
    ? h('span', { class: 'mono' }, path)
    : h(Anchor, { link, open, class: 'mono entry__file', title: `What the run changed in ${path}`, children: path });
}
