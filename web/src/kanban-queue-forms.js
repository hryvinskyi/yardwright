// @ts-check
/**
 * The forms of an item that waits: holding it back, lifting a hold, and its place in the queue. What
 * a person chose stays chosen while the board changes under an open form; when it is gone, the form
 * says so and asks again.
 */

import { placePicked } from './kanban-filled.js';
import { Field, Why } from './kanban-form-parts.js';
import { plain } from './kanban-references.js';
import { h, useState } from './preact.js';

/** @typedef {import('./kanban-dialog.js').BodyProps} BodyProps */

/**
 * The value of a select that changed, handed to `pick`.
 * @param {(value: string) => void} pick
 * @returns {(event: Event) => void}
 */
const picking = (pick) => ({ currentTarget }) => {
  if (currentTarget instanceof HTMLSelectElement) {
    pick(currentTarget.value);
  }
};

/** What a card dropped into the queue asks for where no place of it is seen: the person chooses one. */
export const TO_CHOOSE = 'choose';

/** Holding one item back. @param {BodyProps} props */
export const HoldItem = ({ board, id }) => h(HoldFields, { board, items: id === null ? [] : [id] });

/**
 * Holding items back. One that waits until another is done depends on it, which takes no words of its
 * own; any other hold says what it waits for. None of the items waits for another of them here.
 * @param {{ board: import('./kanban-cards.js').Board, items: readonly number[] }} props
 */
export function HoldFields({ board, items }) {
  const [until, setUntil] = useState('needs_person');
  const [reaches, setReaches] = useState('done');
  const depends = until === 'until_item' && reaches === 'done';
  /** @param {{ value: string, title: string, note: string }} props */
  const mode = ({ value, title, note }) => h(
    'label',
    { class: 'choice', key: value },
    h('input', { type: 'radio', name: 'until', value, checked: until === value, onInput: () => setUntil(value) }),
    h('span', {}, h('b', {}, title), h('small', {}, note)),
  );
  return [
    h('p', { class: 'dim' }, 'A held item leaves Ready.'),
    h(
      'fieldset',
      { class: 'choices' },
      h('legend', {}, 'Until when'),
      mode({ value: 'needs_person', title: 'A person decides', note: 'It waits until somebody lifts the hold.' }),
      mode({ value: 'until_item', title: 'Another item gets there', note: 'The hold lifts by itself.' }),
    ),
    until === 'until_item'
      ? h(
        'div',
        { class: 'fields' },
        h(Field, {
          id: 'kb-item',
          label: 'Which item',
          children: h(
            'select',
            { class: 'input', id: 'kb-item', name: 'item', required: true },
            h('option', { value: '' }, 'Choose…'),
            board.cards
              .filter((one) => one.done === null && !items.includes(one.id))
              .map((one) => h('option', { key: one.id, value: one.id }, `${one.ticket.label} ${one.title}`)),
          ),
        }),
        h(Field, {
          id: 'kb-reaches',
          label: 'Until it is',
          children: h(
            'select',
            { class: 'input', id: 'kb-reaches', name: 'reaches', value: reaches, onInput: picking(setReaches) },
            h('option', { value: 'done' }, 'done'),
            h('option', { value: 'merged' }, 'merged'),
            board.choices.environments.map((name) => h('option', { key: name, value: `deployed:${name}` }, `deployed to ${name}`)),
          ),
        }),
      )
      : null,
    depends
      ? h('p', { class: 'hint' }, `The card names the item it waits for. To say why, comment on ${items.length === 1 ? 'this item' : 'the items'}.`)
      : h(Field, {
        id: 'kb-text',
        label: 'What it waits for',
        children: h('input', { class: 'input', id: 'kb-text', name: 'text', required: true, autocomplete: 'off' }),
      }),
  ];
}

/**
 * Lifting one hold. When somebody else lifts it meanwhile, the form says so.
 * @param {import('./kanban-dialog.js').BodyProps} props
 */
export function LiftHold({ card, pick }) {
  const hold = card?.reasons.flatMap((reason) => (reason.kind === 'hold' ? [reason.hold] : []))
    .find((one) => String(one.id) === pick);
  return hold === undefined
    ? h('p', { class: 'dim' }, 'That hold is gone already.')
    : [
      h('p', { class: 'dim' }, `${hold.label}: ${plain(hold.text)}`),
      h('input', { type: 'hidden', name: 'hold', value: String(hold.id) }),
      h(Why, { id: 'kb-reason' }),
    ];
}

/**
 * The place in the queue. The last place is the one after whatever is last by then; a place before an
 * item that is not ready any more is no place, and has to be chosen again.
 * @param {BodyProps} props
 */
export function Reorder({ board, card, pick }) {
  const [place, setPlace] = useState(pick === '' ? 'top' : pick);
  const others = board.cards.filter((one) => one.column === 'ready' && one.id !== card?.id);
  const last = others.at(-1);
  const places = [
    { value: 'top', words: 'First in the queue' },
    ...others.map((one) => ({ value: `before:${one.id}`, words: `Before ${one.ticket.label} ${one.title}` })),
    ...(last === undefined ? [] : [{ value: `after:${last.id}`, words: 'Last of those that are ready' }]),
  ];
  const wanted = place === 'end' ? places.at(-1) : places.find(({ value }) => value === place);
  const chosen = wanted?.value ?? '';
  return [
    h(Field, {
      id: 'kb-place',
      label: 'Place',
      children: h(
        'select',
        {
          class: 'input',
          id: 'kb-place',
          name: 'place',
          required: true,
          value: chosen,
          onInput: picking((value) => setPlace(placePicked(value))),
        },
        chosen === '' ? h('option', { value: '' }, place === TO_CHOOSE ? 'Choose a place…' : 'Choose again: that item is not ready any more') : null,
        places.map(({ value, words }) => h('option', { key: value, value }, words)),
      ),
    }),
    h(Why, { id: 'kb-reason' }),
  ];
}
