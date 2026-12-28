// @ts-check
/**
 * The branches of an item's claim in its window: what each changes, how far it and its base went
 * apart, and having the base brought in, where a run of the viewer's can do that.
 */

import { plural } from './amount-text.js';
import { isOpen } from './kanban-control.js';
import { mayAsk } from './kanban-next-steps.js';
import { Anchor, Block } from './kanban-parts.js';
import { h } from './preact.js';

/** @typedef {import('./kanban-item.js').Item} Item */
/** @typedef {import('./kanban-item.js').Branch} Branch */
/** @typedef {import('./kanban-cards.js').Card} Card */

/**
 * What a branch changes and where it stands to its base, in words.
 * @param {Branch} branch
 * @returns {string}
 */
export function branchWords({ paths, truncated, base, apart }) {
  const changes = `${plural(paths, 'file')}${truncated ? ' or more' : ''}`;
  if (apart === null) {
    return changes;
  }
  return `${changes} · ${apart.behind === 0 ? `up to date with ${base}` : `${plural(apart.behind, 'commit')} behind ${base}`}`;
}

/**
 * Whether the viewer has reason to bring the base in, and a run that can and was asked for nothing
 * that is still to be done: the base got something the branch of the run does not have, or nobody
 * measured whether it did. What stands on other branches of the item is not the run's.
 * @param {Pick<Item, 'branches'>} item
 * @param {Card | null} card
 * @param {Pick<import('./kanban-control.js').Control, 'orders'>} control
 * @returns {boolean}
 */
export function mayBringBaseIn({ branches }, card, { orders }) {
  const apart = branches.find(({ ofRun }) => ofRun)?.apart ?? null;
  return card !== null && mayAsk(card, 'bring_in_base')
    && !orders.some((order) => order.run === card.run?.run && isOpen(order))
    && (apart === null || apart.behind > 0);
}

/**
 * @param {{
 *   kanban: import('./kanban-store.js').Kanban,
 *   item: Item,
 *   card: Card | null,
 *   control: import('./kanban-control.js').Known,
 *   writable: boolean,
 * }} props
 */
export function Branches({ kanban, item, card, control, writable }) {
  const { branches } = item;
  const bring = writable && mayBringBaseIn(item, card, control)
    ? h('button', { type: 'button', class: 'mini', onClick: () => kanban.ask('bring-in-base', item.id) }, 'Bring the base in…')
    : null;
  const isRowed = branches.some(({ ofRun }) => ofRun);
  if (branches.length === 0 && bring === null) {
    return null;
  }
  return h(Block, {
    title: 'Branches',
    action: isRowed ? null : bring,
    children: branches.length === 0
      ? h('p', { class: 'faint' }, 'How far the branch of the run and its base went apart was not measured yet.')
      : h('ul', { class: 'rowlist' }, branches.map((one) => h(
        'li',
        { key: `${one.branch.main.href} ${one.branch.label}` },
        h('span', { class: 'br' }, h(Anchor, { link: one.branch.main, open: kanban.open, children: one.branch.label })),
        h(
          'span',
          { class: 'r' },
          h('span', { title: one.apart === null ? undefined : `${plural(one.apart.ahead, 'commit')} that ${one.base} does not have` }, branchWords(one)),
          one.ofRun ? bring : null,
        ),
      ))),
  });
}
