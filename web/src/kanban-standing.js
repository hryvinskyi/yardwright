// @ts-check
/**
 * The notices above the board, or in the window of an item that lies over it: why a move was refused,
 * and how what is shown stands with the server.
 */

import { Anchor, SignIn } from './kanban-parts.js';
import { h } from './preact.js';

/** @typedef {import('./kanban-store.js').Kanban} Kanban */
/** @typedef {import('./kanban-store.js').KanbanState} KanbanState */

/** A move that was refused, with the way on. @param {{ kanban: Kanban, state: KanbanState }} props */
export function RefusedMove({ kanban, state: { refused } }) {
  const { next } = refused ?? { next: null };
  return h('div', { role: 'alert' }, refused === null ? null : h(
    'div',
    { class: 'banner banner--warn refusal' },
    h('p', { class: 'banner__text' }, refused.why),
    next === null ? null : 'request' in next
      ? h('button', { type: 'button', class: 'banner__action', onClick: () => kanban.ask(next.request, refused.id, next.pick) }, next.label)
      : h(Anchor, { link: next.link, open: kanban.open, class: 'banner__action', children: next.label }),
    h('button', { type: 'button', class: 'x', 'aria-label': 'Close', onClick: kanban.settle }, '×'),
  ));
}

/**
 * What could not be read again and may be old on the screen; `null` when nothing is.
 * @param {KanbanState} state
 * @returns {string | null}
 */
function stale({ failed, opened }) {
  if (failed) {
    return 'The board could not be read.';
  }
  return opened?.status === 'failed' && opened.item !== null ? 'The item could not be read again.' : null;
}

/**
 * How the board and the open item stand with the server, when they do not simply follow it. The
 * page's frame says that the session ended; the window of an item lies over the frame, so it says it
 * again.
 * @param {{ kanban: Kanban, state: KanbanState, inWindow?: boolean }} props
 */
export function Standing({ kanban, state, inWindow = false }) {
  if (state.stream === 'ended') {
    return !inWindow ? null : h('div', { class: 'banner banner--danger refusal', role: 'alert' }, h('p', { class: 'banner__text' }, 'Your session ended.'), h(SignIn, { class: 'banner__action' }));
  }
  const old = stale(state);
  return old === null
    ? null
    : h('div', { class: 'banner banner--warn refusal', role: 'alert' }, h('p', { class: 'banner__text' }, `${old} What you see may be old.`), h('button', { type: 'button', class: 'banner__action', onClick: () => kanban.refresh() }, 'Read it again'));
}
