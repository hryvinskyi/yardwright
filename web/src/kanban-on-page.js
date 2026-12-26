// @ts-check
/**
 * How the board works with the page it stands in: it hears the page's keys, tells the list of the keys
 * and the search palette what works on it now, and does through the page what a menu asks for beside the
 * board.
 */

import { boardCommands } from './kanban-commands.js';
import { pathOf, spotAt } from './kanban-filter.js';
import { boardKeyGroup, boardKeys } from './kanban-keys.js';
import { useLayoutEffect } from './preact.js';

/** @typedef {import('./kanban-card-parts.js').OpenMenu} OpenMenu */

/**
 * What the board needs of the page it stands in.
 * @typedef {object} PagePorts
 * @property {(text: string) => Promise<void>} copy
 * @property {(link: import('./kanban-references.js').Link) => void} follow opens an address
 * @property {string} origin the address of this service, before a path
 * @property {() => Date} now
 * @property {Pick<import('./browser-alerts.js').BrowserAlerts, 'state' | 'toggle' | 'toggleSound'>} alerts
 * @property {Pick<import('./offers.js').Offers<import('./key-help-view.js').KeyGroup>, 'offer'>} keyHelp
 * @property {Pick<import('./offers.js').Offers<import('./palette-commands.js').Command>, 'offer'>} commands
 */

/**
 * Joins the board to its page for as long as it is drawn.
 * @param {{
 *   root: HTMLElement,
 *   kanban: import('./kanban-store.js').Kanban,
 *   writable: boolean,
 *   page: PagePorts,
 *   menu: OpenMenu | null,
 *   setMenu: (menu: OpenMenu | null) => void,
 * }} board
 * @returns {import('./kanban-menu.js').MenuActions} what a menu does
 */
export function useBoardOnPage({ root, kanban, writable, page, menu, setMenu }) {
  /** @type {import('./kanban-menu.js').MenuActions} */
  const actions = {
    ask: (ask, id, pick) => {
      setMenu(null);
      kanban.ask(ask, id, pick);
    },
    move: (id, to) => {
      setMenu(null);
      kanban.move(id, to);
    },
    follow: (link) => {
      setMenu(null);
      const spot = spotAt(link.href);
      if (spot === null) {
        page.follow(link);
      } else {
        kanban.open(spot.item, spot.session);
      }
    },
    showMoves: () => setMenu(menu === null ? null : { ...menu, kind: 'moves' }),
    copyLink: (item, session = null) => {
      setMenu(null);
      const link = `${page.origin}${pathOf({ item, session })}`;
      page.copy(link).then(() => kanban.say('Link copied.'), () => kanban.say(link));
    },
  };

  useLayoutEffect(() => {
    const onKeyDown = boardKeys({ root, kanban, writable, openMenu: setMenu });
    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
  }, [writable]);
  // The fields a key sends from stand in the windows of the board, which are not always open.
  useLayoutEffect(() => {
    root.toggleAttribute('data-sends', writable);
  }, [writable]);
  useLayoutEffect(() => page.keyHelp.offer(() => [boardKeyGroup(writable)]), [writable]);
  useLayoutEffect(() => page.commands.offer(() => boardCommands({ root, kanban, writable, actions, openMenu: setMenu })));

  return actions;
}
