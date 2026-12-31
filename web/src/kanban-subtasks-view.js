// @ts-check
/**
 * The subtasks in the window of their item, in the order of the queue, each with what can be done about
 * it: moving it past the next one, and taking it out.
 */

import { SendButton } from './connection-view.js';
import { pressSends } from './kanban-form-sending.js';
import { Block, Hidden } from './kanban-parts.js';
import { Mini, RelatedRow } from './kanban-related-row.js';
import { moveAmong } from './kanban-subtask-moves.js';
import { h, useLayoutEffect, useRef } from './preact.js';
import { tr, trWith } from './translate.js';

/** @typedef {import('./kanban-item.js').Related} Related */
/** @typedef {import('./kanban-store.js').Kanban} Kanban */
/** @typedef {import('./kanban-subtask-moves.js').Way} Way */

/** @type {readonly { way: Way, words: string }[]} */
const WAYS = Object.freeze([{ way: 'earlier', words: tr('Earlier') }, { way: 'later', words: tr('Later') }]);

/**
 * Keeps the focus with the button that moves a subtask when its row is drawn elsewhere, or gives it to the
 * other one of that row when the subtask cannot go further.
 * @returns {{ current: HTMLUListElement | null }} the list the rows are in
 */
function useFocusOfMoved() {
  const list = useRef(/** @type {HTMLUListElement | null} */ (null));
  const had = document.activeElement;
  const way = list.current?.contains(had) ? had?.getAttribute('data-way') ?? null : null;
  const id = had?.closest('[data-related]')?.getAttribute('data-related');
  useLayoutEffect(() => {
    if (way === null || document.activeElement !== document.body) {
      return;
    }
    const row = list.current?.querySelector(`[data-related="${id}"]`);
    const button = row?.querySelector(`[data-way="${way}"]`) ?? row?.querySelector('[data-way]');
    if (button instanceof HTMLElement) {
      button.focus();
    }
  });
  return list;
}

/**
 * The buttons that move a subtask among the others. The history of a moved item says why it was moved, so
 * the button says that itself. While one of its moves is on its way neither takes a press.
 * @param {{
 *   kanban: Kanban,
 *   of: import('./kanban-references.js').Named,
 *   subtasks: readonly Related[],
 *   part: Related,
 * }} props `of` is the item they are part of
 */
const Moves = ({ kanban, of, subtasks, part: { id, ticket } }) => WAYS.map(({ way, words }) => {
  const move = moveAmong(subtasks, id, way);
  if (move === null) {
    return null;
  }
  const { label } = move.past.ticket;
  return h(SendButton, {
    key: way,
    type: 'button',
    class: 'mini',
    'data-way': way,
    title: way === 'earlier' ? tr('Moves it in the queue, before {label}', { label }) : tr('Moves it in the queue, after {label}', { label }),
    ...pressSends({ kanban, ask: 'reorder', subject: { id, label: ticket.label } }, [
      ['place', move.place],
      ['reason', `Put ${way === 'earlier' ? 'before' : 'after'} ${label} among the subtasks of ${of.label}`],
    ]),
  }, words, h(Hidden, { children: ` ${tr('in the queue: {label}', { label: ticket.label })}` }));
});

/** @param {{ kanban: Kanban, item: import('./kanban-item.js').Item, writable: boolean }} props */
export function Subtasks({ kanban, item: { id, ticket, subtasks, subtaskCount }, writable }) {
  const list = useFocusOfMoved();
  return subtasks.length === 0 ? null : h(Block, {
    title: tr('Subtasks'),
    count: subtaskCount === null ? null : tr('{done} of {of} done', { done: subtaskCount.done, of: subtaskCount.of }),
    children: h('ul', { class: 'rowlist', ref: list }, subtasks.map((part) => h(RelatedRow, {
      key: part.id,
      item: part,
      kanban,
      children: writable
        ? [
          h(Moves, { key: 'moves', kanban, of: ticket, subtasks, part }),
          h(Mini, {
            key: 'apart',
            onClick: () => kanban.ask('apart', part.id, String(id)),
            children: trWith('Take{label} out…', { label: h(Hidden, { children: ` ${part.ticket.label}` }) }),
          }),
        ]
        : null,
    }))),
  });
}
