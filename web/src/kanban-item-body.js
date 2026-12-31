// @ts-check
/**
 * An item in its window: what it is and what can be done with it on the left, what people say about it
 * and its history on the right.
 */

import { useDropZone } from './kanban-attach-view.js';
import { Branches } from './kanban-branches.js';
import { claimPage } from './kanban-card-work.js';
import { Comments } from './kanban-comments.js';
import { Files } from './kanban-files.js';
import { Impact } from './kanban-impact-view.js';
import { Evidence, Facts, History, Pulls } from './kanban-item-facts.js';
import { EditForm } from './kanban-item-forms.js';
import { CardMenu } from './kanban-menu.js';
import { nextSteps, recordsPulls } from './kanban-next-steps.js';
import { Anchor, Block, Formatted, Icon, Linked } from './kanban-parts.js';
import { Relations, Waits } from './kanban-relations-view.js';
import { Runs } from './kanban-run-view.js';
import { ItemStory } from './kanban-story-view.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-parts.js').Children} Children */
/** @typedef {import('./kanban-item.js').Item} Item */
/** @typedef {import('./kanban-cards.js').Card} Card */
/** @typedef {import('./kanban-window.js').WindowProps} WindowProps */

/**
 * What can be done with the item now: the likeliest step first, then everything else in the menus. The
 * first stands out unless it only undoes work: taking it back from QA, or stopping a run.
 * @param {WindowProps & { card: Card }} props
 */
function Steps({ kanban, card, actions, menu, setMenu }) {
  /** @param {import('./kanban-menu.js').MenuKind} kind */
  const menuButton = (kind) => (/** @type {MouseEvent} */ event) => {
    if (event.currentTarget instanceof HTMLElement) {
      setMenu(menu === null ? { id: card.id, row: '', kind, button: event.currentTarget } : null);
    }
  };
  return h(
    'div',
    { class: 'acts' },
    nextSteps(card).map((step, at) => ('request' in step
      ? h('button', {
        key: step.label,
        type: 'button',
        class: `btn${at === 0 && step.request !== 'from-qa' && step.request !== 'stop' ? ' btn--pri' : ''}`,
        onClick: () => kanban.ask(step.request, card.id, step.pick),
      }, step.label)
      : h(Anchor, { key: step.label, link: step.link, open: kanban.open, class: `btn${card.question ? ' btn--pri' : ''}`, children: step.label }))),
    h('button', { type: 'button', class: 'btn', 'aria-haspopup': 'menu', onClick: menuButton('moves') }, tr('Move…')),
    h('button', {
      type: 'button',
      class: 'btn btn--icon',
      'aria-haspopup': 'menu',
      'aria-label': tr('More actions'),
      onClick: menuButton('actions'),
    }, h(Icon, { name: 'more' })),
    menu === null
      ? null
      : h(CardMenu, { card, kind: menu.kind, button: menu.button, actions, close: () => setMenu(null) }),
  );
}

/** @param {WindowProps & { item: Item, card: Card | null, refusal: Children }} props */
export function ItemBody(props) {
  const { kanban, state, item, card, now, refusal } = props;
  const [editing, setEditing] = useState(() => kanban.draft('edit', item.id).length > 0);
  const edited = useRef(false);
  const editButton = useRef(/** @type {HTMLButtonElement | null} */ (null));
  const { board } = state;
  const writable = board?.writable === true;

  useLayoutEffect(() => {
    if (edited.current && !editing && document.activeElement === document.body) {
      editButton.current?.focus();
    }
    edited.current = editing;
  }, [editing]);

  const attaching = kanban.attachingTo(item.id);
  const { over, takes } = useDropZone(writable ? attaching : null);
  const open = item.holding.kind === 'held' || (card !== null && card.done === null);
  return h(
    'div',
    { class: 'sheet__body' },
    h(
      'div',
      { class: `sheet__main${over ? ' is-over' : ''}`, ...takes },
      h('h2', { class: 'item-title', tabIndex: -1 }, h(Linked, { text: item.title, open: kanban.open })),
      writable && card !== null && card.done === null ? h(Steps, { ...props, card }) : null,
      refusal,
      card?.closedInTracker === true
        ? h('div', { class: 'callout' }, h('p', {}, h('b', {}, tr('The tracker closed it, and a claim still holds it.')), ' ', h('a', { class: 'mini', href: claimPage(card).href }, tr('See the claim'))))
        : null,
      h(Facts, { kanban, item, card, labels: board?.choices.labels ?? [], writable, now }),
      h(ItemStory, { kanban, state, item, card, writable }),
      h(Runs, { kanban, item, card, control: state.control, writable, now }),
      h(Waits, { kanban, item, card, writable, now }),
      editing && board !== null
        ? h(EditForm, { kanban, board, item, close: () => setEditing(false) })
        : h(Block, {
          title: tr('Description'),
          action: writable && open
            ? h('button', { ref: editButton, type: 'button', class: 'mini', onClick: () => setEditing(true) }, tr('Edit'))
            : null,
          children: item.summary === null
            ? h('p', { class: 'prose' }, tr('Nobody described it yet.'))
            : h(Formatted, { text: item.summary, open: kanban.open, class: 'prose' }),
        }),
      h(Files, { kanban, item, attaching, writable, now }),
      h(Relations, { kanban, item, writable, open }),
      h(Pulls, { kanban, item, card, writable, records: writable && card !== null && recordsPulls(card) }),
      h(Branches, { kanban, item, card, control: state.control, conflicts: state.conflicts, writable, copy: props.desk.copy }),
      h(Evidence, { item, open: kanban.open }),
      h(Impact, { kanban, item }),
    ),
    h(
      'div',
      { class: 'sheet__side' },
      board === null ? null : h(Comments, { kanban, board, item, now }),
      h(History, { item, now }),
    ),
  );
}
