// @ts-check
/**
 * How the board works with the page it stands in: it hears the page's keys, tells the list of the keys
 * and the search palette what works on it now, and does through the page what a menu asks for beside the
 * board.
 */

import { boardCommands } from './kanban-commands.js';
import { boardKeyGroup, boardKeys } from './kanban-keys.js';
import { pathOf, spotAt } from './kanban-paths.js';
import { useLayoutEffect } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-card-parts.js').OpenMenu} OpenMenu */

/**
 * What the board needs of the page it stands in.
 * @typedef {object} PagePorts
 * @property {(text: string) => Promise<void>} copy
 * @property {(link: import('./kanban-references.js').Link) => void} follow opens an address
 * @property {string} origin the address of this service, before a path
 * @property {ReturnType<typeof import('./files-way.js').filesWay>} wayTo
 * @property {() => Date} now
 * @property {Pick<import('./browser-alerts.js').BrowserAlerts, 'state' | 'toggle' | 'toggleSound'>} alerts
 * @property {(hidden: import('./kanban-hidden-columns.js').Hidden) => boolean} hideColumns answers whether
 *   the browser keeps the choice
 * @property {(hidden: import('./kanban-hidden-parts.js').Hidden) => boolean} hideParts answers the same
 * @property {string} commandKey the name of the key held for a command on this keyboard
 * @property {Pick<import('./offers.js').Offers<import('./key-help-view.js').KeyGroup>, 'offer'>} keyHelp
 * @property {Pick<import('./offers.js').Offers<import('./palette-commands.js').Command>, 'offer'>} commands
 * @property {import('./command-offer.js').FieldCommands['offer']} offerActions has a field offer what can be
 *   done by `/` in it
 */

/**
 * What the window of an item does through the page: it copies a text and says so, knows how the files on a
 * machine are opened, and has a field offer its actions.
 * @param {Pick<PagePorts, 'copy' | 'wayTo' | 'offerActions'>} page
 * @param {Pick<import('./kanban-store.js').Kanban, 'say'>} kanban
 * @returns {import('./kanban-session.js').Desk}
 */
export const deskOn = (page, kanban) => ({
  wayTo: page.wayTo,
  offerActions: page.offerActions,
  copy: (text, said) => {
    page.copy(text).then(() => kanban.say(said), () => kanban.say(tr('This browser did not let it be copied.')));
  },
});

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
        kanban.open(spot.item, spot.part);
      }
    },
    showMoves: () => setMenu(menu === null ? null : { ...menu, kind: 'moves' }),
    // While cards are marked, the key goes to what can be done with them.
    movesKey: kanban.state().marks.ids.size === 0 ? 'M' : null,
    copyLink: (item, part = null) => {
      setMenu(null);
      const link = `${page.origin}${pathOf({ item, part })}`;
      page.copy(link).then(() => kanban.say(tr('Link copied.')), () => kanban.say(link));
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
  useLayoutEffect(() => page.keyHelp.offer(() => [boardKeyGroup(writable, page.commandKey)]), [writable]);
  useLayoutEffect(() => page.commands.offer(() => boardCommands({ root, kanban, writable, actions, openMenu: setMenu })));

  return actions;
}
