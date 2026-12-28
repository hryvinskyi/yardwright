// @ts-check
/**
 * What stands above the cards: whether they lie in columns or as a list, the alerts of the board, the
 * fields that narrow the cards — whose cards, a person, an area, priorities, and words — and how the
 * list is arranged, or which columns there are.
 */

import { personOf } from './kanban-whose.js';
import { ColumnsChoice } from './kanban-columns-choice.js';
import { PRIORITIES, addressOf, isAmong, narrows, pressed } from './kanban-filter.js';
import { COLUMNS_VIEW, GROUPS, SORTS, groupWords, sortWords } from './kanban-list.js';
import { Hidden } from './kanban-parts.js';
import { isPlainClick } from './inspect-input.js';
import { h, useState } from './preact.js';

/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-store.js').Kanban} Kanban */
/** @typedef {import('./kanban-store.js').KanbanState} KanbanState */

/**
 * A choice of a few, each with an address of its own.
 * @param {{ label: string, choices: readonly { words: string, href: string, on: boolean, pick: () => void }[] }} props
 */
const Segment = ({ label, choices }) => h('nav', { class: 'seg', 'aria-label': label }, choices.map(({ words, href, on, pick }) => h('a', {
  key: words,
  href,
  'aria-current': on ? 'true' : undefined,
  onClick: (/** @type {MouseEvent} */ event) => {
    if (isPlainClick(event)) {
      event.preventDefault();
      pick();
    }
  },
}, words)));

/** Whether the cards lie in columns or as a list. @param {{ kanban: Kanban, state: KanbanState }} props */
export function ViewSwitch({ kanban, state }) {
  const choice = (/** @type {import('./kanban-list.js').Layout['view']} */ view, /** @type {string} */ words) => ({
    words,
    href: addressOf({ ...state, layout: { ...state.layout, view }, spot: null }),
    on: state.layout.view === view,
    pick: () => {
      if (state.layout.view !== view) {
        kanban.arrange({ view });
      }
    },
  });
  return h(Segment, { label: 'View', choices: [choice('board', 'Board'), choice('list', 'List')] });
}

/**
 * Whether the browser calls the person when a run of theirs stops or is ready, and with a sound.
 * @param {{ kanban: Kanban, alerts: import('./kanban-on-page.js').PagePorts['alerts'] }} props
 */
export function AlertSwitch({ kanban, alerts }) {
  const { alerts: stand, sound, note } = alerts.state();
  if (stand === 'unavailable') {
    return null;
  }
  const failed = (/** @type {unknown} */ error) => console.error('yw: the alerts could not be changed', error);
  return h(
    'div',
    { class: 'seg seg--alerts', role: 'group', 'aria-label': 'Browser alerts' },
    h('button', {
      type: 'button',
      'aria-pressed': stand === 'on',
      title: 'Call me in my browser when a run of mine stops or is ready, or an agent asks me something',
      onClick: () => {
        if (stand === 'refused') {
          kanban.say(note);
        } else {
          alerts.toggle().catch(failed);
        }
      },
    }, 'Alerts'),
    stand === 'on'
      ? h('button', { type: 'button', 'aria-pressed': sound, title: 'Call me with a sound too', onClick: () => alerts.toggleSound().catch(failed) }, 'Sound')
      : null,
  );
}

/** @param {{ kanban: Kanban, state: KanbanState }} props */
function Whose({ kanban, state }) {
  const choice = (/** @type {string} */ who, /** @type {string} */ words) => ({
    words,
    href: addressOf({ ...state, filter: { ...state.filter, who }, spot: null }),
    on: state.filter.who === who,
    pick: () => kanban.narrow({ who }),
  });
  return h(Segment, { label: 'Whose', choices: [choice('', 'All'), choice('me', 'Mine'), choice('needs', 'Needs me')] });
}

/**
 * One of a list.
 * @template {string} T
 * @param {{ label: string, value: T, options: readonly T[], words: (option: T) => string, on: boolean, pick: (value: T) => void }} props
 *   `on` when what is chosen is not what stands there at first
 */
const oneOfList = ({ label, value, options, words, on, pick }) => h(
  'select',
  {
    class: `input pick${on ? ' pick--on' : ''}`,
    'aria-label': label,
    onChange: (/** @type {Event} */ event) => {
      const { currentTarget } = event;
      const chosen = options.find((one) => currentTarget instanceof HTMLSelectElement && one === currentTarget.value);
      if (chosen !== undefined) {
        pick(chosen);
      }
    },
  },
  options.map((one) => h('option', { key: one, value: one, selected: one === value }, words(one))),
);

/**
 * A filter chosen from a list, which `label` stands for while it narrows nothing.
 * @param {{ label: string, value: string, options: readonly string[], words?: (option: string) => string, pick: (value: string) => void }} props
 */
const Narrow = ({ label, value, options, words = (option) => option, pick }) => oneOfList({
  label,
  value,
  options: ['', ...options],
  words: (/** @type {string} */ one) => (one === '' ? label : words(one)),
  on: value !== '',
  pick,
});

/** The priorities to show, each pressed on its own; none pressed shows them all. @param {{ pri: string, kanban: Kanban }} props */
const Priorities = ({ pri, kanban }) => h('div', { class: 'seg seg--pri', role: 'group', 'aria-label': 'Priority' }, PRIORITIES.map((one) => h('button', {
  key: one,
  type: 'button',
  'aria-pressed': String(isAmong(pri, one)),
  onClick: () => kanban.narrow({ pri: pressed(pri, one) }),
}, `P${one}`)));

/** What the rows of the list stand under, and in which order. @param {{ kanban: Kanban, layout: import('./kanban-list.js').Layout }} props */
const Arrangement = ({ kanban, layout: { group, sort } }) => [
  oneOfList({ label: 'Group the rows', value: group, options: GROUPS, words: groupWords, on: group !== COLUMNS_VIEW.group, pick: (to) => kanban.arrange({ group: to }) }),
  oneOfList({ label: 'Order the rows', value: sort, options: SORTS, words: sortWords, on: sort !== COLUMNS_VIEW.sort, pick: (to) => kanban.arrange({ sort: to }) }),
];

/**
 * What narrows the board, and how its list is arranged, or which columns it has.
 * @param {{
 *   kanban: Kanban,
 *   state: KanbanState,
 *   cards: readonly Card[],
 *   seen: number,
 *   clear: () => void,
 *   hideColumns: import('./kanban-on-page.js').PagePorts['hideColumns'],
 * }} props
 */
export function Filters({ kanban, state, cards, seen, clear, hideColumns }) {
  const { filter, layout, hidden } = state;
  const [more, setMore] = useState(false);
  const areas = [...new Set(cards.flatMap((card) => card.areas.map((area) => area.full)))].sort();
  const people = [...new Set(cards.flatMap((card) => personOf(card)?.handle ?? []))].sort();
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
    h(Whose, { kanban, state }),
    h('button', {
      type: 'button',
      class: 'btn filters__more',
      'aria-expanded': String(more),
      onClick: () => setMore(!more),
    }, 'Filters', person !== '' || filter.area !== '' || filter.pri !== '' ? h(Hidden, { children: ', some are on' }) : null),
    h(Narrow, {
      label: 'Anyone',
      value: person,
      options: ['nobody', ...people],
      words: (one) => (one === 'nobody' ? 'Nobody' : one),
      pick: (who) => kanban.narrow({ who }),
    }),
    h(Narrow, { label: 'Any area', value: filter.area, options: areas, pick: (area) => kanban.narrow({ area }) }),
    h(Priorities, { pri: filter.pri, kanban }),
    layout.view === 'list' ? h(Arrangement, { kanban, layout }) : h(ColumnsChoice, { hidden, hide: hideColumns, say: kanban.say }),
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
        onClick: clear,
      }, `${seen} of ${cards.length}. Clear filters`)
      : null,
  );
}
