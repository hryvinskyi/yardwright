// @ts-check
/** The fields that narrow the board: whose cards, a person, an area, a priority, and words. */

import { addressOf, narrows } from './kanban-filter.js';
import { Hidden } from './kanban-parts.js';
import { isPlainClick } from './inspect-input.js';
import { h, useState } from './preact.js';

/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-store.js').Kanban} Kanban */
/** @typedef {import('./kanban-store.js').KanbanState} KanbanState */

/** @param {{ filter: import('./kanban-filter.js').Filter, kanban: Kanban }} props */
function Whose({ filter, kanban }) {
  /** @param {string} who @param {string} words */
  const choice = (who, words) => h('a', {
    key: words,
    href: addressOf({ filter: { ...filter, who }, spot: null }),
    'aria-current': filter.who === who ? 'true' : undefined,
    onClick: (/** @type {MouseEvent} */ event) => {
      if (isPlainClick(event)) {
        event.preventDefault();
        kanban.narrow({ who });
      }
    },
  }, words);
  return h('nav', { class: 'seg', 'aria-label': 'Whose' }, choice('', 'All'), choice('me', 'Mine'), choice('needs', 'Needs me'));
}

/**
 * A filter chosen from a list.
 * @param {{ label: string, value: string, options: readonly string[], words?: (option: string) => string, pick: (value: string) => void }} props
 */
const Pick = ({ label, value, options, words = (option) => option, pick }) => h(
  'select',
  {
    class: `input pick${value === '' ? '' : ' pick--on'}`,
    'aria-label': label,
    onChange: (/** @type {Event} */ event) => {
      if (event.currentTarget instanceof HTMLSelectElement) {
        pick(event.currentTarget.value);
      }
    },
  },
  h('option', { value: '', selected: value === '' }, label),
  options.map((one) => h('option', { key: one, value: one, selected: one === value }, words(one))),
);

/**
 * What narrows the board.
 * @param {{ kanban: Kanban, state: KanbanState, cards: readonly Card[], seen: number }} props
 */
export function Filters({ kanban, state: { filter }, cards, seen }) {
  const [more, setMore] = useState(false);
  const areas = [...new Set(cards.flatMap((card) => card.areas.map((area) => area.full)))].sort();
  const people = [...new Set(cards.flatMap((card) => [card.claim?.holder.handle ?? card.done?.by.handle ?? '']))]
    .filter((handle) => handle !== '')
    .sort();
  const person = filter.who === 'me' || filter.who === 'needs' ? '' : filter.who;
  return h(
    'form',
    {
      class: 'filters',
      role: 'search',
      'aria-label': 'Filter the cards',
      'data-open': more ? 'true' : undefined,
      onSubmit: (/** @type {Event} */ event) => event.preventDefault(),
    },
    h(Whose, { filter, kanban }),
    h('button', {
      type: 'button',
      class: 'btn filters__more',
      'aria-expanded': String(more),
      onClick: () => setMore(!more),
    }, 'Filters', person !== '' || filter.area !== '' || filter.pri !== '' ? h(Hidden, { children: ', some are on' }) : null),
    h(Pick, { label: 'Anyone', value: person, options: people, pick: (who) => kanban.narrow({ who }) }),
    h(Pick, { label: 'Any area', value: filter.area, options: areas, pick: (area) => kanban.narrow({ area }) }),
    h(Pick, {
      label: 'Any priority',
      value: filter.pri,
      options: ['0', '1', '2', '3', '4'],
      words: (one) => `P${one}`,
      pick: (pri) => kanban.narrow({ pri }),
    }),
    h('input', {
      class: 'search',
      type: 'search',
      name: 'q',
      value: filter.q,
      placeholder: 'Number, title, area, person',
      'aria-label': 'Find a card',
      onInput: (/** @type {Event} */ event) => {
        if (event.currentTarget instanceof HTMLInputElement) {
          kanban.narrow({ q: event.currentTarget.value });
        }
      },
    }),
    narrows(filter)
      ? h('button', {
        type: 'button',
        class: 'mini',
        onClick: () => kanban.narrow({ who: '', area: '', pri: '', q: '' }),
      }, `${seen} of ${cards.length}. Clear filters`)
      : null,
  );
}
