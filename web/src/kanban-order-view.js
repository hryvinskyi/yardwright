// @ts-check
/**
 * What a machine of the viewer's was asked to do with an item, in its window: how that stands, what
 * the person needs to know beside it, and the ways to ask again or to take the request away.
 */

import { SendButton } from './connection-view.js';
import { isOpen } from './kanban-control.js';
import { orderLine } from './kanban-orders.js';
import { filledWith } from './kanban-filled.js';
import { Refusal } from './kanban-form-sending.js';
import { mayAskAgain } from './kanban-next-steps.js';
import { StateLabel } from './kanban-parts.js';
import { againPicked } from './kanban-start-like.js';
import { h } from './preact.js';
import { tr } from './translate.js';

/**
 * The form that asks for the same again.
 * @type {Readonly<Record<import('./kanban-control.js').OrderKind, 'claim' | 'stop' | 'resume' | 'bring-in-base' | 'publish' | 'retarget' | 'go-on-from'>>}
 */
const FORMS = Object.freeze({
  start: 'claim', stop: 'stop', resume: 'resume', bring_in_base: 'bring-in-base', publish: 'publish', retarget: 'retarget', go_on_from: 'go-on-from',
});

/** What is picked with that form, where it opens with what was asked for. @type {Readonly<Partial<Record<import('./kanban-control.js').OrderKind, (order: number) => string>>>} */
const PICKS = Object.freeze({ start: againPicked });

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
  const again = !isOpen(order) && mayAskAgain(card, order) ? FORMS[order.kind] : null;

  const takeAway = () => {
    if (!sending) {
      kanban.send('withdraw', { id: card.id, label: card.ticket.label }, filledWith([['order', pick]]), [], pick)
        .catch((error) => console.error('yw: a request could not be taken away', error));
    }
  };

  return h(
    'div',
    { class: 'order' },
    h('p', { class: 'run__line', role: 'status' }, h(StateLabel, { label })),
    note === null && command === null
      ? null
      : h('p', { class: 'run__why dim' }, note, command === null ? null : [' ', h('span', { class: 'mono run__command' }, command)]),
    !writable || (again === null && undo === null)
      ? null
      : h(
        'div',
        { class: 'acts' },
        again === null ? null : h('button', { type: 'button', class: 'btn', onClick: () => kanban.ask(again, card.id, PICKS[order.kind]?.(order.id)) }, tr('Try again…')),
        undo === null ? null : h(SendButton, { type: 'button', class: 'btn', 'aria-disabled': sending ? 'true' : undefined, onClick: takeAway }, undo),
      ),
    h(Refusal, { why: sending ? '' : refusal?.why ?? '' }),
  );
}
