// @ts-check
/** The `…` button beside a row of actions, and the menu of what else can be done there. */

import { Icon } from './kanban-parts.js';
import { Menu } from './menu.js';
import { h, useState } from './preact.js';

/**
 * No button is there without entries. An entry runs once the menu is closed and the focus is on the button
 * again, so a dialog that it opens gives the focus back to it.
 * @param {{ label: string, entries: readonly import('./menu.js').Entry[] }} props
 */
export function MoreMenu({ label, entries }) {
  const [button, setButton] = useState(/** @type {HTMLElement | null} */ (null));
  if (entries.length === 0) {
    return null;
  }
  const close = () => setButton(null);
  return [
    h('button', {
      key: 'button',
      type: 'button',
      class: 'card__more',
      'aria-label': label,
      'aria-haspopup': 'menu',
      'aria-expanded': String(button !== null),
      onClick: (/** @type {MouseEvent} */ { currentTarget }) => {
        if (currentTarget instanceof HTMLElement) {
          setButton(currentTarget);
        }
      },
    }, h(Icon, { name: 'more' })),
    button === null ? null : h(Menu, {
      key: 'menu',
      label,
      entries: entries.map((entry) => ({
        ...entry,
        run: () => {
          close();
          button.focus();
          entry.run();
        },
      })),
      button,
      close,
    }),
  ];
}
