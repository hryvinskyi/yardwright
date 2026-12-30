// @ts-check
/**
 * The form of what is done with several cards at once: what it asks once for all of them, the items it
 * is done with, and those it leaves out with the reason. While it is sent it says how far it came, and
 * closing it only stops it. What was not done stays in it with its reason, and can be sent again.
 */

import { filledWith } from './kanban-filled.js';
import { FormDialog } from './kanban-form-dialog.js';
import { Choice, PriorityChoice, Stops, Why } from './kanban-form-parts.js';
import { Lock, Refusal, entriesOf } from './kanban-form-sending.js';
import { HoldFields } from './kanban-queue-forms.js';
import { actOf, markedCards, sorted } from './kanban-together.js';
import { h, useState } from './preact.js';
import { tr, trCount } from './translate.js';

/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-parts.js').Children} Children */
/** @typedef {{ board: import('./kanban-cards.js').Board, cards: readonly Card[] }} FieldsProps `cards` are those the action is done with */

/** The priority of new items is no guess at another one, so none is chosen unless all the cards have the same. @param {FieldsProps} props */
function PriorityFields({ cards }) {
  const [common] = useState(() => {
    const priorities = new Set(cards.map(({ priority }) => priority));
    return priorities.size === 1 ? String([...priorities][0]) : '';
  });
  return [h(PriorityChoice, { id: 'kb-priority', value: common }), h(Why, { id: 'kb-reason' })];
}

/**
 * Fields that say one thing and ask why.
 * @param {string} words
 * @returns {(props: FieldsProps) => Children}
 */
const explained = (words) => () => [h('p', { class: 'dim' }, words), h(Why, { id: 'kb-reason' })];

/**
 * What the form of each action asks.
 * @type {Readonly<Record<import('./kanban-together.js').ActId, (props: FieldsProps) => Children>>}
 */
const FIELDS = Object.freeze({
  priority: PriorityFields,
  label: ({ board: { choices } }) => [
    h(Choice, { id: 'kb-label', name: 'label', label: tr('Label'), names: choices.labels.map(({ name }) => name), value: '', none: tr('Choose…'), required: true }),
    h(Why, { id: 'kb-reason' }),
  ],
  hold: ({ board, cards }) => h(HoldFields, { board, items: cards.map(({ id }) => id) }),
  lift: () => h(Why, { id: 'kb-reason' }),
  release: () => h('p', { class: 'dim' }, tr('Others can take the items and their areas. Work you have not pushed stays in your checkout.')),
  'to-qa': explained(tr('Their areas become free. Whoever holds an item keeps it until it is checked.')),
  'from-qa': explained(tr('They hold no areas any more. Their holders take them again before changing files.')),
  drop: ({ board: { choices } }) => [
    h(
      'p',
      { class: 'dim' },
      tr('Nobody will do them. The items and their history stay readable.'),
      choices.tracker === null ? null : ` ${tr('If one has an issue in the tracker, the issue closes as not planned.')}`,
    ),
    h(Why, { id: 'kb-reason' }),
  ],
});

/** An item in the form, with what is said of it. @param {{ card: Card, words?: string, why?: string }} props */
const Item = ({ card, words = '', why = '' }) => h(
  'li',
  {},
  h('span', { class: 'mono' }, card.ticket.label),
  ' ',
  card.title,
  words === '' ? null : h('small', {}, words),
  why === '' ? null : h('small', { class: 'items__why' }, why),
);

/** @param {{ label: string, children: Children }} props */
const Items = ({ label, children }) => h('ul', { class: 'items', 'aria-label': label }, children);

/**
 * How far the sending came, or what it did.
 * @param {import('./kanban-together-sending.js').Together} together
 */
function standing({ sending, said }) {
  if (sending === null) {
    return said;
  }
  const { at, takes, stopping } = sending;
  return stopping ? tr('Stopping after {at} of {count}…', { at, count: takes.length }) : tr('Sending {at} of {count}…', { at, count: takes.length });
}

/**
 * @param {{
 *   kanban: import('./kanban-store.js').Kanban,
 *   state: import('./kanban-state.js').KanbanState,
 *   board: import('./kanban-cards.js').Board,
 *   together: import('./kanban-together-sending.js').Together,
 * }} props
 */
export function TogetherForm({ kanban, state, board, together }) {
  const act = actOf(together.act);
  const { sending, undone, picks } = together;
  const { takes, leaves } = sending ?? sorted(act, markedCards(state), picks);
  const whyOf = new Map(undone.map(({ card, why }) => [card.id, why]));
  // An item that was not done for certain may have left the board since: it is named all the same.
  const others = [...takes, ...leaves.map(({ card }) => card)];
  const gone = undone.filter(({ card }) => others.every(({ id }) => id !== card.id));
  const stops = takes.length === 0 ? tr('Nothing is left to do this with.') : null;
  const busy = sending !== null;
  return h(FormDialog, {
    title: act.title(trCount('1 item', '{count} items', takes.length)),
    send: act.send,
    ends: act.ends,
    ofMarked: true,
    busy,
    stops,
    stays: busy,
    close: kanban.endTogether,
    putAway: { words: busy ? tr('Stop') : tr('Cancel'), run: kanban.endTogether },
    submit: ({ currentTarget }) => {
      if (currentTarget instanceof HTMLFormElement) {
        kanban.sendTogether(filledWith(entriesOf(currentTarget)))
          .catch((error) => console.error('yw: the marked cards could not all be sent', error));
      }
    },
    children: [
      h(Lock, { busy, children: h(FIELDS[together.act], { board, cards: takes }) }),
      takes.length === 0 ? null : h(Items, {
        label: tr('Done with'),
        children: takes.map((card) => h(Item, { key: card.id, card, words: act.tells?.(card, picks.get(card.id) ?? ''), why: whyOf.get(card.id) })),
      }),
      gone.length === 0 ? null : h(Items, { label: tr('Not marked any more'), children: gone.map(({ card, why }) => h(Item, { key: card.id, card, why })) }),
      leaves.length === 0 ? null : h(
        'div',
        { class: 'items__part' },
        h('p', { class: 'items__head' }, trCount('1 marked item left out', '{count} marked items left out', leaves.length)),
        h(Items, { label: tr('Left out'), children: leaves.map(({ card, why }) => h(Item, { key: card.id, card, words: whyOf.get(card.id) ?? why })) }),
      ),
      h(Stops, { why: stops }),
      h('p', { class: 'form-stops', role: 'status' }, standing(together)),
      h(Refusal, { why: together.why }),
    ],
  });
}
