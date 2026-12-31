// @ts-check
/**
 * What stands above the cards: whether they lie in columns or as a list, the fields that narrow them —
 * whose cards, people, an area, labels, priorities, and words — their order, what the rows of a list stand under,
 * and what the board shows at all.
 */

import { Segment, oneOfList } from './choices-view.js';
import { personOf } from './kanban-whose.js';
import { NOBODY, PRIORITIES, UNLABELLED, addressOf, isAmong, labelPressed, labelsIn, namesIn, narrows, personPressed, pressed } from './kanban-filter.js';
import { Label } from './kanban-label-view.js';
import { withChosen } from './kanban-labels.js';
import { COLUMNS_VIEW, GROUPS, SORTS, groupWords, isTheQueues, sortWords } from './kanban-list.js';
import { Icon } from './kanban-parts.js';
import { ShowChoice } from './kanban-show-choice.js';
import { TickList } from './kanban-tick-list.js';
import { h, useState } from './preact.js';
import { tr, trCount, trOf } from './translate.js';

/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-store.js').Kanban} Kanban */
/** @typedef {import('./kanban-state.js').KanbanState} KanbanState */

/** What stands for whose cards are shown when that is everybody's. */
const ANYONE = tr('Anyone');

/** What stands for the labels when cards with any are shown, and with none. */
const ANY_LABEL = tr('Any label');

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
  return h(Segment, { label: tr('View'), choices: [choice('board', tr('Board')), choice('list', trOf('a view', 'List'))] });
}

/** @param {{ kanban: Kanban, state: KanbanState }} props */
function Whose({ kanban, state }) {
  const choice = (/** @type {string} */ who, /** @type {string} */ words) => ({
    words,
    href: addressOf({ ...state, filter: { ...state.filter, who }, spot: null }),
    on: state.filter.who === who,
    pick: () => kanban.narrow({ who }),
  });
  return h(Segment, { label: tr('Whose'), choices: [choice('', trOf('cards', 'All')), choice('me', trOf('cards', 'Mine')), choice('needs', tr('Needs me'))] });
}

/**
 * A filter chosen from a list, which `label` stands for while it narrows nothing.
 * @param {{ label: string, value: string, options: readonly string[], pick: (value: string) => void }} props
 */
const Narrow = ({ label, value, options, pick }) => oneOfList({
  label,
  value,
  options: ['', ...options],
  words: (/** @type {string} */ one) => (one === '' ? label : one),
  on: value !== '',
  pick,
});

/** The priorities to show, each pressed on its own; none pressed shows them all. @param {{ pri: string, kanban: Kanban }} props */
const Priorities = ({ pri, kanban }) => h('div', { class: 'seg seg--pri', role: 'group', 'aria-label': tr('Priority') }, PRIORITIES.map((one) => h('button', {
  key: one,
  type: 'button',
  'aria-pressed': String(isAmong(pri, one)),
  onClick: () => kanban.narrow({ pri: pressed(pri, one) }),
}, `P${one}`)));

/**
 * Whose cards to show, any of several people. One that is chosen stays in the list when no card of theirs
 * is left.
 * @param {{ kanban: Kanban, who: string, cards: readonly Card[] }} props
 */
function People({ kanban, who, cards }) {
  const chosen = namesIn(who);
  const people = new Set([...cards.flatMap((card) => personOf(card)?.handle ?? []), ...chosen]);
  people.delete(NOBODY);
  const words = (/** @type {string} */ name) => (name === NOBODY ? tr('Nobody') : name);
  const [first, ...others] = chosen;
  return h(TickList, {
    about: tr('Cards of:'),
    words: first === undefined ? ANYONE : others.length === 0 ? words(first) : trCount('1 person', '{count} people', chosen.length),
    on: first !== undefined,
    groups: [{
      name: tr('Whose cards'),
      ticks: [NOBODY, ...[...people].sort()].map((name) => ({
        id: name,
        name: words(name),
        on: chosen.includes(name),
        turn: () => kanban.narrow({ who: personPressed(who, name) }),
      })),
    }],
    reset: first === undefined ? null : { words: ANYONE, pick: () => kanban.narrow({ who: '' }) },
  });
}

/**
 * Cards with which labels to show, any of several. One that is chosen stays in the list when the project
 * has it no more. A project without labels has nothing to choose.
 * @param {{ kanban: Kanban, label: string, labels: readonly import('./kanban-labels.js').Label[] }} props
 */
function Labels({ kanban, label, labels }) {
  const chosen = labelsIn(label);
  if (labels.length === 0 && chosen.length === 0) {
    return null;
  }
  const words = (/** @type {string} */ name) => (name === UNLABELLED ? tr('No label') : name);
  const [first, ...others] = chosen;
  const tick = (/** @type {string} */ name) => ({
    id: name,
    name: words(name),
    on: chosen.includes(name),
    turn: () => kanban.narrow({ label: labelPressed(label, name) }),
  });
  return h(TickList, {
    about: tr('Cards with:'),
    words: first === undefined ? ANY_LABEL : others.length === 0 ? words(first) : trCount('1 label', '{count} labels', chosen.length),
    on: first !== undefined,
    groups: [{
      name: tr('Labels'),
      ticks: [
        tick(UNLABELLED),
        ...withChosen(labels, chosen.filter((name) => name !== UNLABELLED)).map((one) => ({ ...tick(one.name), drawn: h(Label, { label: one }) })),
      ],
    }],
    reset: first === undefined ? null : { words: ANY_LABEL, pick: () => kanban.narrow({ label: '' }) },
  });
}

/** What the rows of the list stand under. @param {{ kanban: Kanban, group: import('./kanban-list.js').GroupBy }} props */
const Grouping = ({ kanban, group }) => oneOfList({
  label: tr('Group the rows'),
  value: group,
  options: GROUPS,
  words: groupWords,
  on: group !== COLUMNS_VIEW.group,
  pick: (to) => kanban.arrange({ group: to }),
});

/**
 * The order of the cards, and the same from its end. The queue has no other end: a person changes it by
 * hand.
 * @param {{ kanban: Kanban, layout: import('./kanban-list.js').Layout }} props
 */
const Ordering = ({ kanban, layout: { sort, way } }) => h(
  'div',
  { class: 'ordering' },
  oneOfList({
    label: tr('Order the cards'),
    value: sort,
    options: SORTS,
    words: sortWords,
    on: sort !== COLUMNS_VIEW.sort,
    pick: (to) => kanban.arrange({ sort: to, way: '' }),
  }),
  isTheQueues(sort) ? null : h('button', {
    type: 'button',
    class: `btn btn--icon${way === 'back' ? ' btn--on' : ''}`,
    'aria-label': tr('Reverse the order'),
    title: tr('Reverse the order'),
    'aria-pressed': String(way === 'back'),
    onClick: () => kanban.arrange({ way: way === 'back' ? '' : 'back' }),
  }, h(Icon, { name: 'turn' })),
);

/**
 * How many of the choices behind the button of a narrow window are not what they are at first.
 * @param {KanbanState} state
 * @returns {number}
 */
function setBehind({ filter, layout, hidden, hiddenParts }) {
  const asList = layout.view === 'list';
  return [
    namesIn(filter.who).length > 0,
    filter.area !== '',
    filter.label !== '',
    filter.pri !== '',
    asList && layout.group !== COLUMNS_VIEW.group,
    layout.sort !== COLUMNS_VIEW.sort,
    hiddenParts.size > 0 || (!asList && hidden.size > 0),
  ].filter(Boolean).length;
}

/**
 * What narrows the board, how its cards are arranged, and what it shows.
 * @param {{
 *   kanban: Kanban,
 *   state: KanbanState,
 *   cards: readonly Card[],
 *   labels: readonly import('./kanban-labels.js').Label[],
 *   seen: number,
 *   clear: () => void,
 *   page: import('./kanban-on-page.js').PagePorts,
 * }} props
 */
export function Filters({ kanban, state, cards, labels, seen, clear, page }) {
  const { filter, layout, hidden, hiddenParts } = state;
  const [more, setMore] = useState(false);
  const areas = [...new Set(cards.flatMap((card) => card.areas.map((area) => area.full)))].sort();
  const asList = layout.view === 'list';
  const set = setBehind(state);
  return h(
    'form',
    {
      class: 'filters',
      role: 'search',
      'aria-label': tr('Filter the cards'),
      'data-open': more ? 'true' : undefined,
      onSubmit: (/** @type {Event} */ event) => event.preventDefault(),
    },
    h(Whose, { kanban, state }),
    h('button', {
      type: 'button',
      class: `btn filters__more${set > 0 ? ' btn--on' : ''}`,
      'aria-expanded': String(more),
      onClick: () => setMore(!more),
    }, set === 0 ? tr('Filters') : tr('Filters · {count} set', { count: set })),
    h(People, { kanban, who: filter.who, cards }),
    h(Narrow, { label: tr('Any area'), value: filter.area, options: areas, pick: (area) => kanban.narrow({ area }) }),
    h(Labels, { kanban, label: filter.label, labels }),
    h(Priorities, { pri: filter.pri, kanban }),
    asList ? h(Grouping, { kanban, group: layout.group }) : null,
    h(Ordering, { kanban, layout }),
    h(ShowChoice, { asList, columns: hidden, parts: hiddenParts, page, say: kanban.say }),
    h('input', {
      class: 'search',
      type: 'search',
      name: 'q',
      value: filter.q,
      placeholder: tr('Number, title, label…'),
      'aria-label': tr('Find a card'),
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
      }, `${tr('{here} of {count}', { here: seen, count: cards.length })}. ${tr('Clear filters')}`)
      : null,
  );
}
