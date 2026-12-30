// @ts-check
/**
 * The notices above the board, or in the window of an item that lies over it: why a move was refused,
 * and how what is shown stands with the server.
 */

import { useConnection } from './connection-view.js';
import { READ_AGAIN, connectionWords } from './connection-words.js';
import { Anchor, SignIn } from './kanban-parts.js';
import { h } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-store.js').Kanban} Kanban */
/** @typedef {import('./kanban-state.js').KanbanState} KanbanState */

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
    h('button', { type: 'button', class: 'x', 'aria-label': tr('Close'), onClick: kanban.settle }, '×'),
  ));
}

/**
 * What stands between the board, or the open item, and the server. The page's frame says that the session
 * ended, or that the page does not follow the work; the window of an item lies over the frame, so it says it
 * again.
 * @param {{ kanban: Kanban, state: KanbanState, now: Date, inWindow?: boolean }} props
 */
export function Standing({ kanban, state: { board, failed, isOver, opened }, now, inWindow = false }) {
  const connection = useConnection();
  if (isOver) {
    return !inWindow ? null : h('div', { class: 'banner banner--danger refusal', role: 'alert' }, h('p', { class: 'banner__text' }, tr('Your session ended.')), h(SignIn, { class: 'banner__action' }));
  }
  const readAgain = (/** @type {() => void} */ read) => h('button', { type: 'button', class: 'banner__action', onClick: read }, READ_AGAIN);
  const again = readAgain(() => kanban.refresh());
  if (board === null) {
    return failed ? h('div', { class: 'banner banner--warn refusal', role: 'alert' }, h('p', { class: 'banner__text' }, tr('The board could not be read.')), again) : null;
  }
  if (inWindow && connection.link !== 'live') {
    return h('div', { class: 'banner banner--warn refusal' }, h('p', { class: 'banner__text' }, connectionWords(connection, now)), connection.link === 'quiet' ? readAgain(connection.again) : null);
  }
  return opened?.status === 'failed' && opened.item !== null
    ? h('div', { class: 'banner banner--warn refusal', role: 'alert' }, h('p', { class: 'banner__text' }, tr('The item could not be read again. What you see may be old.')), again)
    : null;
}
