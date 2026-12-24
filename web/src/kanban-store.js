// @ts-check
/**
 * What the board shows and what a person did to it: the board and the open item as last read, the
 * filters, the form asked for, the last refusal. Every change goes to the server and the board is
 * read again; nothing is shown as done before the server says so.
 *
 * Several reads may be under way at once — one for an event, one after the person's own change — so
 * each is numbered, and an answer older than the one shown is dropped.
 */

import { pickedIn } from './kanban-filled.js';
import { addressOf, placeOf } from './kanban-filter.js';
import { holdToLift, planMove } from './kanban-moves.js';
import { createdItem } from './kanban-outcomes.js';
import { createSending } from './kanban-sending.js';

/** How long what was said stays, in milliseconds. */
const SAID_MS = 5000;

/**
 * The item whose window is open: being read, shown, not in this project, or not readable now.
 * @typedef {object} Opened
 * @property {number} id
 * @property {'reading' | 'shown' | 'missing' | 'failed'} status
 * @property {import('./kanban-item.js').Item | null} item as last read
 */

/**
 * A form a person asked for: about which item, and what they picked with it — where in the queue a
 * dragged card was dropped, or which hold to lift.
 * @typedef {{ ask: import('./kanban-requests.js').Ask, id: number | null, pick: string }} Asked
 */

/**
 * A move that was refused.
 * @typedef {{ id: number, why: string, next: import('./kanban-moves.js').WayOn | null }} Refused
 */

/**
 * @typedef {object} KanbanState
 * @property {import('./kanban-cards.js').Board | null} board `null` until it is read
 * @property {boolean} failed whether the last read of the board failed
 * @property {import('./live-stream.js').StreamState} stream
 * @property {import('./kanban-filter.js').Filter} filter
 * @property {Opened | null} opened
 * @property {Asked | null} asked
 * @property {Refused | null} refused
 * @property {string} said the last thing done, for a moment
 * @property {{ card: number, turn: number }} focus the card to give the focus to, once per turn; an
 *   open window keeps it
 */

/**
 * @template H
 * @typedef {object} StoreDeps
 * @property {import('./kanban-gateway.js').KanbanGateway} gateway
 * @property {{ href(): string, push(path: string): void, replace(path: string): void }} address
 * @property {import('./coalesce.js').Timer<H>} timer
 * @property {() => void} onSignedOut
 */

/** @typedef {ReturnType<typeof createKanban>} Kanban */

/**
 * @template H
 * @param {StoreDeps<H>} deps
 */
export function createKanban({ gateway, address, timer, onSignedOut }) {
  const at = placeOf(address.href());
  /** @type {KanbanState} */
  let state = {
    board: null,
    failed: false,
    stream: 'live',
    filter: at.filter,
    opened: at.item === null ? null : { id: at.item, status: 'reading', item: null },
    asked: null,
    refused: null,
    said: '',
    focus: { card: 0, turn: 0 },
  };
  /** @type {Set<() => void>} */
  const listeners = new Set();
  const stopped = new AbortController();
  /** @type {{ handle: H } | null} */
  let saying = null;
  let asked = 0;
  let shown = { board: 0, item: 0 };

  /** @param {Partial<KanbanState>} change */
  const set = (change) => {
    state = { ...state, ...change };
    listeners.forEach((listener) => listener());
  };

  const signedOut = () => {
    set({ stream: 'ended' });
    onSignedOut();
  };

  /** @param {string} words */
  const say = (words) => {
    if (saying !== null) {
      timer.clear(saying.handle);
    }
    saying = { handle: timer.set(() => set({ said: '' }), SAID_MS) };
    set({ said: words });
  };

  /** @param {number} turn */
  const readBoard = async (turn) => {
    const answer = await gateway.board(stopped.signal);
    if (turn < shown.board) {
      return;
    }
    if (answer.kind === 'signed-out') {
      signedOut();
      return;
    }
    if (answer.kind === 'ok') {
      shown = { ...shown, board: turn };
      set({ board: answer.value, failed: false });
      return;
    }
    set({ failed: true });
  };

  /** @param {number} turn @param {number} id */
  const readItem = async (turn, id) => {
    const answer = await gateway.item(id, stopped.signal);
    if (state.opened?.id !== id || turn < shown.item) {
      return;
    }
    if (answer.kind === 'signed-out') {
      signedOut();
      return;
    }
    shown = { ...shown, item: turn };
    set({
      opened: answer.kind === 'ok'
        ? { id, status: 'shown', item: answer.value }
        : { id, status: answer.kind, item: answer.kind === 'missing' ? null : state.opened.item },
    });
  };

  /** Reads the board and the open item again. */
  const refresh = async () => {
    asked += 1;
    const turn = asked;
    const { opened } = state;
    await Promise.all([readBoard(turn), ...(opened === null ? [] : [readItem(turn, opened.id)])]);
  };

  /**
   * The window of an item, or the board alone, with no form left over it.
   * @param {number | null} id
   * @returns {Pick<KanbanState, 'opened' | 'asked' | 'refused'>}
   */
  const showing = (id) => ({ opened: id === null ? null : { id, status: 'reading', item: null }, asked: null, refused: null });

  /** @param {number} id */
  const read = (id) => {
    asked += 1;
    return readItem(asked, id);
  };

  /** @param {number} id @returns {import('./kanban-cards.js').Card | null} */
  const card = (id) => state.board?.cards.find((one) => one.id === id) ?? null;

  /** @param {number} id @returns {Pick<KanbanState, 'focus'>} */
  const focusOn = (id) => ({ focus: { card: id, turn: state.focus.turn + 1 } });

  /**
   * The form of a request. Which hold is lifted is settled here, so the form never turns to another
   * when somebody else lifts it meanwhile: the one that was picked, or else the one that keeps the
   * card where it is.
   * @param {import('./kanban-requests.js').Ask} ask
   * @param {number | null} id
   * @param {string} pick
   * @returns {Pick<KanbanState, 'asked' | 'refused'>}
   */
  const asking = (ask, id, pick) => {
    const about = ask === 'lift' && pick === '' && id !== null ? card(id) : null;
    return { asked: { ask, id, pick: about === null ? pick : String(holdToLift(about)?.id ?? '') }, refused: null };
  };

  const requests = createSending({
    deliver: gateway.send,
    readBack: refresh,
    say,
    redraw: () => set({}),
    onSignedOut: signedOut,
  });

  return {
    state: () => state,

    /** @param {() => void} listener @returns {() => void} */
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },

    refresh,
    card,
    say,

    /** @param {import('./live-stream.js').StreamState} stream */
    follow(stream) {
      set({ stream });
    },

    /** Shows what the address names, after the browser went back or forward. */
    showAddress() {
      const place = placeOf(address.href());
      const moved = place.item !== (state.opened?.id ?? null);
      set({ filter: place.filter, ...(moved ? showing(place.item) : {}) });
      return moved && place.item !== null ? read(place.item) : Promise.resolve();
    },

    /** Opens the window of an item. @param {number} id */
    open(id) {
      address.push(addressOf({ filter: state.filter, item: id }));
      set(showing(id));
      return read(id);
    },

    /** Closes the window and gives the focus back to the item's card. */
    close() {
      const { opened } = state;
      if (opened !== null) {
        address.push(addressOf({ filter: state.filter, item: null }));
        set({ ...showing(null), ...focusOn(opened.id) });
      }
    },

    /** @param {Partial<import('./kanban-filter.js').Filter>} change */
    narrow(change) {
      const filter = { ...state.filter, ...change };
      address.replace(addressOf({ filter, item: state.opened?.id ?? null }));
      set({ filter });
    },

    /**
     * Opens the form of a request.
     * @param {import('./kanban-requests.js').Ask} ask
     * @param {number | null} id
     * @param {string} [pick]
     */
    ask(ask, id, pick = '') {
      set(asking(ask, id, pick));
    },

    /** Closes the form and gives the focus back to the card it was about. */
    dismiss() {
      const id = state.asked?.id ?? null;
      set({ asked: null, ...(id === null ? {} : focusOn(id)) });
    },

    /**
     * Asks for what putting a card into a column means, or says why it cannot be put there.
     * @param {number} id
     * @param {import('./kanban-cards.js').ColumnId} to
     * @param {string} [place] where in the queue it was dropped, which only a reorder asks about
     */
    move(id, to, place = '') {
      const moved = card(id);
      if (moved === null) {
        return;
      }
      const plan = planMove(moved, to);
      if (plan.ok) {
        set(asking(plan.request, id, plan.request === 'reorder' ? place : ''));
      } else {
        set({ asked: null, refused: { id, why: plan.why, next: plan.next } });
      }
    },

    /** Takes the refusal away and gives the focus back to its card. */
    settle() {
      if (state.refused !== null) {
        set({ refused: null, ...focusOn(state.refused.id) });
      }
    },

    progress: requests.progress,
    draft: requests.draft,
    keep: requests.keep,
    forget: requests.forget,

    /**
     * Sends a filled form. Once its request is made, closes the dialog that sent it, and one opened
     * again for it meanwhile unless something else was picked with that one than was sent, and gives
     * the focus to the card it was about.
     * @param {import('./kanban-requests.js').Ask} ask
     * @param {import('./kanban-requests.js').Subject | null} subject the item it is about; none for a new one
     * @param {import('./kanban-filled.js').Filled} filled
     * @param {readonly import('./kanban-requests.js').Similar[]} similar the items it answers about
     * @param {string} [pick] what was picked with it
     * @returns {Promise<import('./kanban-sending.js').Sent>}
     */
    async send(ask, subject, filled, similar, pick = '') {
      const sender = state.asked;
      const sent = await requests.send(ask, subject, filled, similar, pick);
      const form = state.asked;
      const answered = form === sender || form?.pick === '' || form?.pick === pickedIn(ask, filled);
      if (sent.kind === 'done' && form?.ask === ask && form.id === (subject?.id ?? null) && answered) {
        set({ asked: null, ...focusOn(subject?.id ?? createdItem(sent.body)) });
      }
      return sent;
    },

    /** Stops every read under way. */
    stop() {
      stopped.abort();
      listeners.clear();
      if (saying !== null) {
        timer.clear(saying.handle);
      }
    },
  };
}
