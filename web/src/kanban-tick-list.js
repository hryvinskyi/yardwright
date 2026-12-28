// @ts-check
/** A button above the board with a list to tick things in. */

import { DropList } from './kanban-drop-list.js';
import { Hidden, Icon } from './kanban-parts.js';
import { h } from './preact.js';

/**
 * A box of the list, with its name as `drawn` when that is more than the words. One that is `fixed`
 * cannot be turned.
 * @typedef {{
 *   id: string,
 *   name: string,
 *   drawn?: import('./preact.js').ComponentChildren,
 *   on: boolean,
 *   fixed?: boolean,
 *   turn: () => void,
 * }} Tick
 */

/**
 * @param {{
 *   about?: string,
 *   words: string,
 *   on: boolean,
 *   groups: readonly { name: string, ticks: readonly Tick[] }[],
 *   reset: { words: string, pick: () => void } | null,
 * }} props `words` are on the button, after `about`, which only a screen reader says; `on` when what is
 *   ticked is not what is at first, and `reset` brings that back
 */
export const TickList = ({ about = '', words, on, groups, reset }) => h(DropList, {
  class: `btn${on ? ' btn--on' : ''}`,
  words: [
    about === '' ? null : h(Hidden, { children: `${about} ` }),
    h('span', { class: 'drop-list__words' }, words),
    h(Icon, { name: 'down' }),
  ],
  children: (toButton) => [
    groups.map(({ name, ticks }) => h(
      'div',
      { key: name, class: 'drop-list__group', role: 'group', 'aria-label': name },
      ticks.map((tick) => h(
        'label',
        { key: tick.id, class: 'check' },
        h('input', { type: 'checkbox', checked: tick.on, disabled: tick.fixed === true, onChange: tick.turn }),
        tick.drawn ?? tick.name,
      )),
    )),
    reset === null ? null : h('button', {
      type: 'button',
      class: 'mini',
      onClick: () => {
        reset.pick();
        toButton();
      },
    }, reset.words),
  ],
});
