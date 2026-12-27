// @ts-check
/**
 * Where on the board a person is: which window is open, what the filters leave and how the cards are
 * laid out. The address of the page names all of it, so the browser goes back to it and it can be sent
 * to somebody.
 */

import { addressOf, placeOf } from './kanban-filter.js';

/** @typedef {import('./kanban-filter.js').Session} Session */
/** @typedef {import('./kanban-filter.js').Spot} Spot */
/** @typedef {import('./kanban-store.js').KanbanState} KanbanState */
/** @typedef {import('./kanban-store.js').Opened} Opened */

/** The address of the page. @typedef {{ href(): string, push(path: string): void, replace(path: string): void }} Address */

/** What an open window shows. @param {Opened | null} opened @returns {Spot | null} */
const spotOf = (opened) => (opened === null ? null : { item: opened.id, session: opened.session });

/**
 * The window an address opens. What was read of the item stays while its window turns to a run of it
 * and back.
 * @param {Spot | null} spot
 * @param {Opened | null} before
 * @returns {Opened | null}
 */
function openedAt(spot, before) {
  if (spot === null) {
    return null;
  }
  const { item: id, session } = spot;
  return before?.id === id ? { ...before, session } : { id, session, status: 'reading', item: null };
}

/**
 * What the board shows first, by the address of its page.
 * @param {string} href
 * @returns {Pick<KanbanState, 'filter' | 'layout' | 'opened'>}
 */
export function shownFirst(href) {
  const { filter, layout, spot } = placeOf(href);
  return { filter, layout, opened: openedAt(spot, null) };
}

/** The focus as it goes to a card, once more. @param {Pick<KanbanState, 'focus'>} state @param {number} id @returns {Pick<KanbanState, 'focus'>} */
export const focusOn = ({ focus }, id) => ({ focus: { card: id, turn: focus.turn + 1 } });

/**
 * @param {object} deps
 * @param {Address} deps.address
 * @param {() => KanbanState} deps.state
 * @param {(change: Partial<KanbanState>) => void} deps.set
 * @param {Pick<ReturnType<typeof import('./kanban-reads.js').createReads>, 'item' | 'run'>} deps.reads
 */
export function createPlace({ address, state, set, reads }) {
  /**
   * Shows the window of an item, or the board alone, with no form left over it.
   * @param {Spot | null} spot
   * @param {Partial<KanbanState>} [change] what else changes with it
   */
  const show = (spot, change = {}) => {
    set({ ...change, opened: openedAt(spot, state().opened), asked: null, together: null, refused: null });
    reads.run.watch();
  };

  return {
    /** Shows what the address names, after the browser went back or forward. */
    showAddress() {
      const { filter, layout, spot } = placeOf(address.href());
      if (addressOf({ filter, layout, spot }) === addressOf({ filter, layout, spot: spotOf(state().opened) })) {
        set({ filter, layout });
        return Promise.resolve();
      }
      show(spot, { filter, layout });
      return spot === null ? Promise.resolve() : reads.item(spot.item);
    },

    /**
     * Opens the window of an item, or what a run of it did in that window.
     * @param {number} item
     * @param {Session | null} [session]
     */
    open(item, session = null) {
      const spot = { item, session };
      address.push(addressOf({ ...state(), spot }));
      show(spot);
      return reads.item(item);
    },

    /** Closes the window and gives the focus back to the item's card. */
    close() {
      const { opened } = state();
      if (opened !== null) {
        address.push(addressOf({ ...state(), spot: null }));
        show(null, focusOn(state(), opened.id));
      }
    },

    /** @param {Partial<import('./kanban-filter.js').Filter>} change */
    narrow(change) {
      const filter = { ...state().filter, ...change };
      address.replace(addressOf({ ...state(), filter, spot: spotOf(state().opened) }));
      set({ filter });
    },

    /**
     * Lays the cards out in another way. Going from the columns to the list, or back, is a step the
     * browser can take back; other groups or another order of the same list are not.
     * @param {Partial<import('./kanban-list.js').Layout>} change
     */
    arrange(change) {
      const { filter, layout: before, opened } = state();
      const layout = { ...before, ...change };
      const path = addressOf({ filter, layout, spot: spotOf(opened) });
      if (layout.view === before.view) {
        address.replace(path);
      } else {
        address.push(path);
      }
      set({ layout });
    },
  };
}
