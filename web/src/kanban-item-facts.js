// @ts-check
/**
 * What is known of an item, in its window: its facts, its pull requests, the evidence that its work
 * holds, and its history.
 */

import { ItemLabels } from './kanban-label-picker.js';
import { mayBeginIn } from './kanban-next-steps.js';
import { Anchor, AreaTag, Block, Hidden, Linked, Reference, StateLabel, When, Who } from './kanban-parts.js';
import { pullNamed } from './kanban-pull-names.js';
import { pullStateText } from './kanban-pulls.js';
import { Parent } from './kanban-relations-view.js';
import { pullPicked } from './kanban-start-like.js';
import { h } from './preact.js';
import { tr, trWith } from './translate.js';

/** @typedef {import('./kanban-parts.js').Children} Children */
/** @typedef {import('./kanban-item.js').Item} Item */
/** @typedef {import('./kanban-cards.js').Card} Card */

/** @param {{ name: string, children: Children }} props */
const Fact = ({ name, children }) => h('div', {}, h('dt', { class: 'label' }, name), h('dd', {}, children));

/**
 * What the last check of the work came to: the word, the commit, who said so and when, and under them what
 * the check found and why that may not be so any more.
 * @param {{ qa: import('./kanban-qa.js').Qa, open: import('./kanban-parts.js').Open, now: Date }} props
 */
const Checked = ({ qa: { label, commit, by, at, summary, note }, open, now }) => [
  h(StateLabel, { label }),
  commit === null ? null : h('span', { class: 'mono' }, commit),
  h(Who, { person: by }),
  h('span', { class: 'faint' }, h(When, { at, now })),
  h('p', { class: 'checked' }, h(Linked, { text: summary, open }), note === null ? null : h('span', { class: 'faint' }, ` ${note}`)),
];

/**
 * @param {{
 *   kanban: import('./kanban-store.js').Kanban,
 *   item: Item,
 *   card: Card | null,
 *   labels: readonly import('./kanban-labels.js').Label[],
 *   writable: boolean,
 *   now: Date,
 * }} props `labels` are the project's
 */
export function Facts({ kanban, item, card, labels, writable, now }) {
  const { holding } = item;
  return h(
    'dl',
    { class: 'item-facts' },
    h(Fact, { name: tr('Stage'), children: item.stage }),
    item.parent === null ? null : h(Fact, { name: tr('Part of'), children: h(Parent, { kanban, item, writable }) }),
    holding.kind === 'held'
      ? h(Fact, {
        name: tr('Held by'),
        children: [
          h(Who, { person: holding.holder }),
          h('a', { class: 'lnk faint', href: holding.href }, trWith('since {time} on {host}', { time: h(When, { at: holding.since, now }), host: h('span', { class: 'mono' }, holding.host) })),
        ],
      })
      : null,
    h(Fact, {
      name: card?.claim === null || card === null ? tr('Areas it will touch') : tr('Areas'),
      children: (card?.areas ?? item.areas).length === 0
        ? h('span', { class: 'faint' }, tr('None named'))
        : (card?.areas ?? item.areas).map((area) => h(AreaTag, { key: area.full, area })),
    }),
    item.details
      .filter((detail) => detail.value !== null)
      .map((detail) => h(Fact, { key: detail.label, name: detail.label, children: detail.value })),
    h(Fact, {
      name: tr('Created by'),
      children: [
        item.trackerAuthor === null ? h(Who, { person: item.createdBy }) : h('b', {}, item.trackerAuthor),
        h('span', { class: 'faint' }, h(When, { at: item.created, now })),
      ],
    }),
    item.labels.length === 0 && !writable ? null : h(Fact, { name: tr('Labels'), children: h(ItemLabels, { kanban, item, labels, writable }) }),
    item.qa === null ? null : h(Fact, { name: tr('QA'), children: h(Checked, { qa: item.qa, open: kanban.open, now }) }),
  );
}

/**
 * Gives a pull request to the viewer's agents, where that can be done.
 * @param {{ kanban: import('./kanban-store.js').Kanban, card: Card | null, title: string }} props `title` is its
 *   full name
 */
function ToAgents({ kanban, card, title }) {
  const named = pullNamed(title);
  return card === null || named === null || !mayBeginIn(card, named)
    ? null
    : h('button', { type: 'button', class: 'mini r', onClick: () => kanban.ask('claim', card.id, pullPicked(title)) }, tr('Have agents work on it…'));
}

/**
 * The pull requests of the item. Whoever works on it by hand records another here, and takes back one
 * that is still open; where no run is at work, agents can be given an open one.
 * @param {{ kanban: import('./kanban-store.js').Kanban, item: Item, card: Card | null, records: boolean, writable: boolean }} props
 */
export const Pulls = ({ kanban, item: { id, pullRequests }, card, records, writable }) => (pullRequests.length === 0
  ? null
  : h(Block, {
    title: tr('Pull requests'),
    action: records
      ? h('button', { type: 'button', class: 'mini', onClick: () => kanban.ask('record-pr', id) }, tr('Record another…'))
      : null,
    children: h('ul', { class: 'rowlist' }, pullRequests.map(({ pr, state, deployedTo, conflicts }) => h(
      'li',
      { key: pr.title },
      h(Reference, { named: pr, open: kanban.open }),
      h('span', { class: `tag${state === 'open' ? ' tag--review' : ''}` }, pullStateText(state)),
      conflicts ? h('span', { class: 'tag tag--bad' }, tr('conflicts with its base')) : null,
      deployedTo.length === 0 ? null : h('span', { class: 'r' }, tr('on {names}', { names: deployedTo.join(', ') })),
      writable && state === 'open' ? h(ToAgents, { kanban, card, title: pr.title }) : null,
      records && state === 'open'
        ? h(
          'button',
          { type: 'button', class: 'mini r', onClick: () => kanban.ask('drop-pr', id, pr.title) },
          tr('Take back'),
          h(Hidden, { children: ` ${pr.label}` }),
          '…',
        )
        : null,
    ))),
  }));

/** @param {{ item: Item, open: (id: number) => void }} props */
export const Evidence = ({ item, open }) => (item.evidence.length === 0
  ? null
  : h(Block, {
    title: tr('Evidence'),
    children: item.evidence.map(({ by, head, cut }, at) => h(
      'div',
      { class: 'evidence', key: at },
      h(Who, { person: by }),
      h('pre', { class: 'mono' }, h(Linked, { text: head, open }), cut ? '…' : ''),
    )),
  }));

/** @param {{ item: Item, now: Date }} props */
export const History = ({ item, now }) => (item.history.length === 0
  ? null
  : h(
    'details',
    { class: 'more-facts' },
    h('summary', {}, tr('History')),
    h('ul', { class: 'story' }, item.history.map((entry, at) => h(
      'li',
      { key: `${entry.at.toISOString()} ${at}` },
      h('span', { class: 'faint' }, h(When, { at: entry.at, now })),
      h(
        'div',
        {},
        entry.who === null ? null : h('b', {}, `${entry.who.handle} `),
        entry.label,
        entry.reason === null ? null : h('span', { class: 'dim' }, `: ${entry.reason}`),
        entry.changes.map((change) => h(
          'p',
          { class: 'faint', key: change.field },
          `${change.field}: ${change.before} → ${change.after}`,
        )),
      ),
    ))),
    item.historyGoesOn ? h('a', { class: 'mini', href: `/ui/items/${item.id}` }, tr('The whole history')) : null,
  ));
