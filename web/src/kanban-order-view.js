// @ts-check
/**
 * What a machine of the viewer's was asked to do with an item, in its window: how that stands, what
 * the person needs to know beside it, and the ways to ask again or to take the request away.
 */

import { isOpen } from './kanban-control.js';
import { orderLine } from './kanban-orders.js';
import { filledWith } from './kanban-filled.js';
import { Refusal } from './kanban-form-sending.js';
import { mayAsk } from './kanban-moves.js';
import { StateLabel } from './kanban-parts.js';
import { h } from './preact.js';

/** The form that asks for the same again. @type {Readonly<Record<import('./kanban-control.js').OrderKind, 'claim' | 'stop' | 'resume'>>} */
const FORMS = Object.freeze({ start: 'claim', stop: 'stop', resume: 'resume' });

/**
 * @param {{
 *   kanban: import('./kanban-store.js').Kanban,
 *   card: import('./kanban-cards.js').Card,
 *   order: import('./kanban-control.js').Order,
 *   control: import('./kanban-control.js').Known,
 *   writable: boolean,
 * }} props
 */
export function OrderView({ kanban, card, order, control, writable }) {
  const { label, note, command, undo } = orderLine(order, control);
  const pick = String(order.id);
  const { sending, refusal } = kanban.progress('withdraw', card.id, pick);
  const again = !isOpen(order) && mayAsk(card, order.kind);

  /** The line goes with its buttons, so the focus they had goes to the window's title. */
  const takeAway = () => {
    if (sending) {
      return;
    }
    kanban.send('withdraw', { id: card.id, label: card.ticket.label }, filledWith([['order', pick]]), [], pick).then(
      ({ kind }) => {
        if (kind === 'done') {
          kanban.keepFocus(card.id);
        }
      },
      (error) => console.error('yw: a request could not be taken away', error),
    );
  };

  return h(
    'div',
    { class: 'order' },
    h('p', { class: 'run__line', role: 'status' }, h(StateLabel, { label })),
    note === null && command === null
      ? null
      : h('p', { class: 'run__why dim' }, note, command === null ? null : [' ', h('span', { class: 'mono run__command' }, command)]),
    !writable || (!again && undo === null)
      ? null
      : h(
        'div',
        { class: 'acts' },
        again ? h('button', { type: 'button', class: 'btn', onClick: () => kanban.ask(FORMS[order.kind], card.id) }, 'Try again…') : null,
        undo === null ? null : h('button', { type: 'button', class: 'btn', 'aria-disabled': sending ? 'true' : undefined, onClick: takeAway }, undo),
      ),
    h(Refusal, { why: sending ? '' : refusal?.why ?? '' }),
  );
}
