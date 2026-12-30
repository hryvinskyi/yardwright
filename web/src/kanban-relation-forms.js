// @ts-check
/**
 * The forms about an item and another one: what it is part of, what it waits for, and how the two
 * relate. One that takes something back says so when that is gone meanwhile, and sends nothing.
 */

import { linkPicked } from './kanban-filled.js';
import { nameIn } from './kanban-find-item.js';
import { Field, Stops, Why, useNamedItem } from './kanban-form-parts.js';
import { isPartOf, parentNow, sameWork, waitingMeans } from './kanban-relations.js';
import { h, useState } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-dialog.js').BodyProps} BodyProps */
/** @typedef {import('./kanban-dialog.js').Fields} Fields */

/** How an item can relate to another, in the words of its form. */
const RELATIONS = Object.freeze([
  ['follow_up', tr('It follows that item up')],
  ['sibling', tr('It is a sibling of that item')],
  ['twin', tr('It is the same work in another repository')],
  ['found_at', tr('It was found while working on that item')],
  ['differs', tr('It only looks like that item')],
  ['same', tr('It is the same work as that item')],
]);

/** Making the item part of another. @param {BodyProps} props @returns {Fields} */
export function usePartOf(props) {
  const { stops, field } = useNamedItem(props);
  const parent = parentNow(props);
  return {
    stops,
    fields: [
      field,
      parent === null ? null : h('p', { class: 'dim' }, tr('It is part of {label} now, and an item is part of one other at most.', { label: parent.ticket.label })),
      h(Why, { id: 'kb-reason' }),
      h(Stops, { why: stops }),
    ],
  };
}

/** Taking the item out of what it is part of. @param {BodyProps} props @returns {Fields} */
export function apart(props) {
  const { board, pick } = props;
  const stops = isPartOf(props, pick) ? null : tr('It is not part of that item any more.');
  return {
    stops,
    fields: [
      stops === null
        ? [
          h('p', { class: 'dim' }, tr('The item stays as it is. It is no longer part of {label}.', { label: nameIn(board.cards, pick) })),
          h('input', { type: 'hidden', name: 'parent', value: pick }),
          h(Why, { id: 'kb-reason' }),
        ]
        : null,
      h(Stops, { why: stops }),
    ],
  };
}

/** Saying what the item waits for. @param {BodyProps} props @returns {Fields} */
export function useWait(props) {
  const { stops, field } = useNamedItem(props);
  return {
    stops,
    fields: [
      h('p', { class: 'dim' }, waitingMeans(props.card)),
      field,
      h(Stops, { why: stops }),
    ],
  };
}

/** Taking back what the item waits for. @param {BodyProps} props @returns {Fields} */
export function waitNoMore({ item, pick }) {
  const blocker = item?.waitsFor.find((one) => String(one.id) === pick);
  if (blocker === undefined) {
    const stops = tr('It does not wait for that item any more.');
    return { stops, fields: h(Stops, { why: stops }) };
  }
  return {
    stops: null,
    fields: [
      h('p', { class: 'dim' }, tr('It no longer waits for {label} {title}.', { label: blocker.ticket.label, title: blocker.title })),
      blocker.imported
        ? h('p', { class: 'hint' }, tr('The tracker says that it waits, too. Change it there as well, or the next import brings it back.'))
        : null,
      h('input', { type: 'hidden', name: 'item', value: pick }),
    ],
  };
}

/** Linking the item to another. @param {BodyProps} props @returns {Fields} */
export function useLink(props) {
  const { named, stops: unnamed, field } = useNamedItem(props);
  const [kind, setKind] = useState('');
  const same = kind === 'same' ? sameWork(props.board.cards, props.id, named) : null;
  const stops = unnamed ?? same?.stops ?? null;
  return {
    stops,
    fields: [
      field,
      h(Field, {
        id: 'kb-kind',
        label: tr('How they relate'),
        children: h(
          'select',
          {
            class: 'input',
            id: 'kb-kind',
            name: 'kind',
            required: true,
            value: kind,
            onInput: (/** @type {Event} */ { currentTarget }) => {
              if (currentTarget instanceof HTMLSelectElement) {
                setKind(currentTarget.value);
              }
            },
          },
          h('option', { value: '' }, tr('Choose…')),
          RELATIONS.map(([value, words]) => h('option', { key: value, value }, words)),
        ),
      }),
      same === null ? null : h('p', { class: 'callout' }, same.words),
      h(Stops, { why: stops }),
    ],
  };
}

/** Taking a link back. @param {BodyProps} props @returns {Fields} */
export function unlink({ item, pick }) {
  const link = item?.links.find((one) => linkPicked(one) === pick);
  if (link === undefined) {
    const stops = tr('That link is gone already.');
    return { stops, fields: h(Stops, { why: stops }) };
  }
  return {
    stops: null,
    fields: [
      h('p', { class: 'dim' }, `${link.relation} ${link.other.label} ${link.title}`),
      Object.entries({ from: link.from, to: link.to, kind: link.kind }).map(([name, value]) => h('input', { key: name, type: 'hidden', name, value: String(value) })),
      h(Why, { id: 'kb-reason' }),
    ],
  };
}
