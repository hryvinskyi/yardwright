// @ts-check
/**
 * What the window of an item says of the items around it: what it is part of, its subtasks, what it
 * waits for, what waits for it and its links, each with what can be done about it. A part with
 * nothing in it is not drawn.
 */

import { linkPicked } from './kanban-filled.js';
import { reasonText } from './kanban-card-work.js';
import { partOfPick } from './kanban-new-item.js';
import { Block, Hidden, Linked, Reference, When } from './kanban-parts.js';
import { h } from './preact.js';

/** @typedef {import('./kanban-parts.js').Children} Children */
/** @typedef {import('./kanban-item.js').Item} Item */
/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-store.js').Kanban} Kanban */

/** @param {{ children: Children, onClick: () => void }} props */
const Mini = ({ children, onClick }) => h('button', { type: 'button', class: 'mini', onClick }, children);

/**
 * Another item: its name, which opens its window, its title and where it stands.
 * @param {{ item: import('./kanban-item.js').Related, kanban: Kanban, children?: Children }} props
 */
const RelatedRow = ({ item: { ticket, title, state, finished }, kanban, children }) => h(
  'li',
  { class: finished ? 'row--over' : undefined },
  h(Reference, { named: ticket, open: kanban.open }),
  h('span', { class: 'row__name' }, title),
  h('span', { class: 'r' }, state, children),
);

/** What the item is part of. @param {{ kanban: Kanban, item: Item, writable: boolean }} props */
export function Parent({ kanban, item: { id, parent }, writable }) {
  return parent === null ? null : [
    h(Reference, { named: parent.ticket, open: kanban.open }),
    h('span', {}, parent.title),
    h('span', { class: 'faint' }, parent.state),
    writable ? h(Mini, { onClick: () => kanban.ask('part-of', id), children: 'Change…' }) : null,
    writable ? h(Mini, { onClick: () => kanban.ask('apart', id, String(parent.id)), children: 'Take it out…' }) : null,
  ];
}

/**
 * What a person can do about a hold: lift it, or answer the run that asked. A run's own question is
 * never lifted here, as the run would wait on for an answer nobody could give any more.
 * @param {{ kanban: Kanban, card: Card, hold: import('./kanban-references.js').Hold }} props
 */
function HoldStep({ kanban, card, hold }) {
  const asked = card.reasons.some((reason) => reason.kind === 'hold' && reason.question && reason.hold.id === hold.id);
  if (!asked) {
    return h('button', { type: 'button', class: 'mini r', onClick: () => kanban.ask('lift', card.id, String(hold.id)) }, 'Lift…');
  }
  if (card.question) {
    return h('a', { class: 'mini r', href: '/ui/questions' }, 'Answer it');
  }
  return card.claim?.mine === true ? h('span', { class: 'faint r' }, 'Answered') : null;
}

/**
 * What holds the item back: its holds, each with what can be done about it, the items it waits for,
 * finished ones too, and the areas it needs that somebody holds.
 * @param {{ kanban: Kanban, item: Item, card: Card | null, writable: boolean, now: Date }} props
 */
export function Waits({ kanban, item, card, writable, now }) {
  const areas = card?.reasons.filter((reason) => reason.kind === 'area') ?? [];
  // Nothing keeps finished work back but what its check left for a person.
  const canStep = (/** @type {import('./kanban-references.js').Hold} */ hold) => card?.done === null || hold.id === item.qa?.hold;
  if (item.holds.length + item.waitsFor.length + areas.length === 0) {
    return null;
  }
  return h(Block, {
    title: 'Waits for',
    children: h(
      'ul',
      { class: 'rowlist' },
      item.holds.map((hold) => h(
        'li',
        { key: `hold-${hold.id}` },
        h(
          'span',
          {},
          h('b', {}, hold.label),
          hold.item === null ? null : [' ', h(Reference, { named: hold.item, open: kanban.open })],
          ': ',
          h(Linked, { text: hold.text, open: kanban.open }),
          h(
            'span',
            { class: 'faint row__more' },
            hold.detail === null ? null : `${hold.detail.replace(/\.$/, '')} · `,
            'since ',
            h(When, { at: hold.set, now }),
          ),
        ),
        writable && card !== null && canStep(hold) ? h(HoldStep, { kanban, card, hold }) : null,
      )),
      item.waitsFor.map((blocker) => h(RelatedRow, {
        key: `item-${blocker.id}`,
        item: blocker,
        kanban,
        children: writable
          ? h(Mini, {
            onClick: () => kanban.ask('wait-no-more', item.id, String(blocker.id)),
            children: ['Stop waiting', h(Hidden, { children: ` for ${blocker.ticket.label}` }), '…'],
          })
          : null,
      })),
      areas.map((reason) => h('li', { key: `area-${reason.area.full}` }, h('span', {}, `It ${reasonText(reason)}.`))),
    ),
  });
}

/** The subtasks of the item, in the order of the queue. @param {{ kanban: Kanban, item: Item, writable: boolean }} props */
const Subtasks = ({ kanban, item: { id, subtasks, subtaskCount }, writable }) => (subtasks.length === 0
  ? null
  : h(Block, {
    title: 'Subtasks',
    count: subtaskCount === null ? null : `${subtaskCount.done} of ${subtaskCount.of} done`,
    children: h('ul', { class: 'rowlist' }, subtasks.map((part) => h(RelatedRow, {
      key: part.id,
      item: part,
      kanban,
      children: writable
        ? h(Mini, {
          onClick: () => kanban.ask('apart', part.id, String(id)),
          children: ['Take ', h(Hidden, { children: `${part.ticket.label} ` }), 'out…'],
        })
        : null,
    }))),
  }));

/** What waits for the item. @param {{ kanban: Kanban, item: Item }} props */
const HoldsBack = ({ kanban, item: { holdsBack } }) => (holdsBack.length === 0
  ? null
  : h(Block, {
    title: 'Holds back',
    children: h('ul', { class: 'rowlist' }, holdsBack.map((waiting) => h(RelatedRow, { key: waiting.id, item: waiting, kanban }))),
  }));

/** The links of the item to others. @param {{ kanban: Kanban, item: Item, writable: boolean }} props */
const Links = ({ kanban, item: { id, links }, writable }) => (links.length === 0
  ? null
  : h(Block, {
    title: 'Links',
    children: h('ul', { class: 'rowlist' }, links.map((link) => h(
      'li',
      { key: linkPicked(link) },
      h('span', { class: 'faint' }, link.relation),
      h(Reference, { named: link.other, open: kanban.open }),
      h('span', { class: 'row__name' }, link.title),
      writable && link.removable
        ? h('span', { class: 'r' }, h(Mini, {
          onClick: () => kanban.ask('unlink', id, linkPicked(link)),
          children: ['Take back', h(Hidden, { children: ` the link to ${link.other.label}` }), '…'],
        }))
        : null,
    ))),
  }));

/**
 * The items around this one, and what adds to them while the item is `open`.
 * @param {{ kanban: Kanban, item: Item, writable: boolean, open: boolean }} props
 */
export const Relations = ({ kanban, item, writable, open }) => [
  h(Subtasks, { kanban, item, writable }),
  h(HoldsBack, { kanban, item }),
  h(Links, { kanban, item, writable }),
  writable && open
    ? h(
      'div',
      { class: 'acts' },
      h(Mini, { onClick: () => kanban.ask('new', null, partOfPick(item.id)), children: 'Add a subtask…' }),
      item.parent === null ? h(Mini, { onClick: () => kanban.ask('part-of', item.id), children: 'Make it part of…' }) : null,
      h(Mini, { onClick: () => kanban.ask('wait', item.id), children: 'Say what it waits for…' }),
      h(Mini, { onClick: () => kanban.ask('link', item.id), children: 'Link it…' }),
    )
    : null,
];
