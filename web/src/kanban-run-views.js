// @ts-check
/** The ways between the views of a run in the window of its item. */

import { Anchor } from './kanban-parts.js';
import { pathOf } from './kanban-paths.js';
import { h } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-paths.js').RunPart} RunPart */

/**
 * What of the run to show: the steps of its agents, the files it changed, or what its programs printed.
 * @param {{ kanban: import('./kanban-store.js').Kanban, item: number, part: RunPart, files: number | null }} props
 */
export function Views({ kanban, item, part, files }) {
  const { run, session, helper, shows } = part;
  /** @param {RunPart} to @param {boolean} here @param {import('./kanban-parts.js').Children} children */
  const view = (to, here, children) => h(Anchor, {
    link: { href: pathOf({ item, part: to }), outside: false },
    open: kanban.open,
    ...(here ? { 'aria-current': /** @type {const} */ ('true') } : {}),
    children,
  });
  return h(
    'nav',
    { class: 'seg session__views', 'aria-label': tr('What of the run to show') },
    view({ run, helper, ...(session === undefined ? {} : { session }) }, shows === undefined, tr('Steps')),
    view({ run, helper: null, shows: 'changes' }, shows === 'changes', [tr('Changes'), files === null ? null : [' ', h('span', { class: 'k' }, files)]]),
    view({ run, helper: null, shows: 'output' }, shows === 'output', tr('Output')),
  );
}
