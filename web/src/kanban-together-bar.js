// @ts-check
/**
 * The bar under the board while cards are marked: how many, and what can be done with them at once. An
 * action that is not done with all of them says with how many.
 */

import { Hidden } from './kanban-parts.js';
import { markedCards, offered } from './kanban-together.js';
import { h } from './preact.js';
import { tr, trCount } from './translate.js';

/**
 * How many cards are marked is told in an element that stands there before the first one is: what comes
 * into the page together with its words is not read out.
 * @param {{ kanban: import('./kanban-store.js').Kanban, state: import('./kanban-state.js').KanbanState }} props
 */
export function TogetherBar({ kanban, state }) {
  const cards = markedCards(state);
  const none = cards.length === 0;
  return h(
    'div',
    { class: none ? undefined : 'mark-bar' },
    h('p', { role: 'status' }, none ? '' : trCount('1 card marked', '{count} cards marked', cards.length)),
    none ? null : h('button', { type: 'button', class: 'mini', onClick: () => kanban.clearMarks() }, tr('Clear')),
    none ? null : h(
      'div',
      { class: 'acts', role: 'group', 'aria-label': tr('Marked cards') },
      offered(state).map(({ act, count }) => h(
        'button',
        { key: act.id, type: 'button', class: 'btn', onClick: () => kanban.startTogether(act.id) },
        act.label,
        count === cards.length ? null : h('span', { class: 'mark-bar__of' }, h(Hidden, { children: ` ${tr('for')} ` }), tr('{here} of {count}', { here: count, count: cards.length })),
      )),
    ),
  );
}
