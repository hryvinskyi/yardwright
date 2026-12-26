// @ts-check
/**
 * What the board shows and what a person did to it: the board and the open item as last read, the
 * filters, the form asked for, the last refusal, the steps of the run a person looks at and what it
 * changed, their remarks on that, and what the person's machines do for the board. Every change goes to the server and the board is read again;
 * nothing is shown as done before the server says so. The machines are read apart from the board, so
 * a fault of theirs leaves it as it is.
 */

import { UNREAD, createBrief } from './kanban-brief.js';
import { holdToLift } from './kanban-card-work.js';
import { NOTHING_READ } from './kanban-changes-feed.js';
import { hasOwnRunAtWork, ownRun } from './kanban-cards.js';
import { withTending } from './kanban-control.js';
import { openControlFeed } from './kanban-control-feed.js';
import { pickedIn } from './kanban-filled.js';
import { addressOf, placeOf } from './kanban-filter.js';
import { nameIn } from './kanban-find-item.js';
import { planMove } from './kanban-moves.js';
import { copyPicked, startedFrom } from './kanban-new-item.js';
import { ITEM_CHANGED, createdItem } from './kanban-outcomes.js';
import { createReads } from './kanban-reads.js';
import { createRemarkBox } from './kanban-remark-box.js';
import { createRemarkSending } from './kanban-remark-sending.js';
import { discardOf } from './kanban-requests.js';
import { createSending } from './kanban-sending.js';
import { createUploads } from './kanban-uploads.js';

/** How long what was said stays, in milliseconds. */
const SAID_MS = 5000;

/** @typedef {import('./kanban-filter.js').Session} Session */

/**
 * The item whose window is open: being read, shown, not in this project, or not readable now.
 * @typedef {object} Opened
 * @property {number} id
 * @property {Session | null} session the run whose steps the window shows, or none
 * @property {'reading' | 'shown' | 'missing' | 'failed'} status
 * @property {import('./kanban-item.js').Item | null} item as last read
 */

/**
 * A form a person asked for: about which item, and what they picked with it — where in the queue a
 * dragged card was dropped, which hold to lift, which run is meant, or what a new item is part of.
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
 * @property {import('./kanban-list.js').Layout} layout
 * @property {Opened | null} opened
 * @property {import('./kanban-feed.js').FeedState | null} feed the steps of the run in the window;
 *   `null` until the item says that the run is the viewer's
 * @property {import('./kanban-changes-feed.js').Latest<import('./kanban-changes.js').Changes>} changes what the run in the window changed
 * @property {import('./kanban-changes-feed.js').Latest<import('./kanban-reviewers.js').Reviewers>} reviewers what its reviewers said
 * @property {import('./kanban-control.js').Known} control what the viewer's machines do for the board
 * @property {Asked | null} asked
 * @property {boolean} looked whether the machines were read since the form that is open asked for them
 * @property {import('./kanban-brief.js').Brief} brief what the item says that the last form of a claim or of a copy shows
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
 * @property {() => boolean} hidden whether nobody can see the page
 * @property {() => string} newKey a name nobody else gives to a sending
 * @property {() => Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>} storage where the tab keeps things
 * @property {() => Date} now
 * @property {() => void} onSignedOut
 */

/** @typedef {ReturnType<typeof createKanban>} Kanban */

/** The requests a machine of the viewer's is asked for. @type {ReadonlySet<import('./kanban-requests.js').Ask>} */
const ASKS_MACHINE = new Set(/** @type {const} */ (['claim', 'stop', 'resume', 'bring-in-base']));

/** The requests that only the steps of a run show. @type {ReadonlySet<import('./kanban-requests.js').Ask>} */
const OF_STEPS = new Set(/** @type {const} */ (['tell', 'untell', 'remark']));

/**
 * What each request is about when nothing was picked with it, for those that depend on what the card
 * shows as the form opens: the hold that keeps the card where it is, or the run on it.
 * @type {Readonly<Partial<Record<import('./kanban-requests.js').Ask, (card: import('./kanban-cards.js').Card) => string>>>}
 */
const MEANT = Object.freeze({
  lift: (card) => String(holdToLift(card)?.id ?? ''),
  stop: (card) => ownRun(card)?.run ?? '',
  resume: (card) => ownRun(card)?.run ?? '',
  'bring-in-base': (card) => ownRun(card)?.run ?? '',
});

/** What an open window shows. @param {Opened | null} opened @returns {import('./kanban-filter.js').Spot | null} */
const spotOf = (opened) => (opened === null ? null : { item: opened.id, session: opened.session });

/**
 * The item whose words the form of a request shows, by the item it is about and what was picked.
 * @type {Readonly<Partial<Record<import('./kanban-requests.js').Ask, (id: number | null, pick: string) => number | null>>>}
 */
const READ_FOR = Object.freeze({
  claim: (id) => id,
  new: (_, pick) => copyPicked(pick),
});

/**
 * @template H
 * @param {StoreDeps<H>} deps
 */
export function createKanban({ gateway, address, timer, hidden, newKey, storage, now, onSignedOut }) {
  const at = placeOf(address.href());

  /**
   * The window an address opens. What was read of the item stays while its window turns to a run of it
   * and back.
   * @param {import('./kanban-filter.js').Spot | null} spot
   * @param {Opened | null} before
   * @returns {Opened | null}
   */
  const openedAt = (spot, before) => {
    if (spot === null) {
      return null;
    }
    const { item: id, session } = spot;
    return before?.id === id ? { ...before, session } : { id, session, status: 'reading', item: null };
  };

  const control = openControlFeed({
    read: gateway.control,
    timer,
    hidden,
    held: () => state.asked !== null && ASKS_MACHINE.has(state.asked.ask),
    works: () => state.board?.cards.some(hasOwnRunAtWork) ?? false,
    onChange: () => set({ control: control.state(), board: state.board === null ? null : tended(state.board) }),
    onSignedOut: () => signedOut(),
  });

  /** @type {KanbanState} */
  let state = {
    board: null,
    failed: false,
    stream: 'live',
    filter: at.filter,
    layout: at.layout,
    opened: openedAt(at.spot, null),
    feed: null,
    changes: NOTHING_READ,
    reviewers: NOTHING_READ,
    control: control.state(),
    asked: null,
    looked: false,
    brief: UNREAD,
    refused: null,
    said: '',
    focus: { card: 0, turn: 0 },
  };
  /** @type {Set<() => void>} */
  const listeners = new Set();
  /** @type {{ handle: H } | null} */
  let saying = null;

  /** @param {Partial<KanbanState>} change */
  const set = (change) => {
    state = { ...state, ...change };
    if (change.board) {
      control.wake();
    }
    listeners.forEach((listener) => listener());
  };

  /**
   * The board, each run on it with what its machine says of it.
   * @param {import('./kanban-cards.js').Board} board
   */
  const tended = (board) => ({ ...board, cards: withTending(board.cards, control.state()) });

  /** The page is told once, whichever of the reads under way finds it first. */
  const signedOut = () => {
    if (state.stream === 'ended') {
      return;
    }
    reads.leaveRun();
    control.stop();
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

  const reads = createReads({
    read: {
      ...gateway,
      board: async (signal) => {
        const answer = await gateway.board(signal);
        return answer.kind === 'ok' ? { kind: 'ok', value: tended(answer.value) } : answer;
      },
    },
    timer,
    hidden,
    state: () => state,
    set,
    onSignedOut: signedOut,
  });

  const brief = createBrief({ read: gateway.item, onChange: (read) => set({ brief: read }), onSignedOut: signedOut });

  /** Reads the board and the open item again, and beside them what the machines do. */
  const refresh = () => {
    control.news();
    return reads.all();
  };

  /**
   * Reads again what shows that a request was made.
   * @param {import('./kanban-requests.js').Ask} ask
   */
  const readBack = async (ask) => {
    if (OF_STEPS.has(ask)) {
      await reads.newSteps();
      return;
    }
    const machines = control.news();
    await Promise.all([reads.all(), ...(ASKS_MACHINE.has(ask) || ask === 'withdraw' ? [machines] : [])]);
  };

  /**
   * Shows the window of an item, or the board alone, with no form left over it.
   * @param {import('./kanban-filter.js').Spot | null} spot
   * @param {Partial<KanbanState>} [change] what else changes with it
   */
  const show = (spot, change = {}) => {
    set({ ...change, opened: openedAt(spot, state.opened), asked: null, refused: null });
    reads.watch();
  };

  /** @param {number} id @returns {import('./kanban-cards.js').Card | null} */
  const card = (id) => state.board?.cards.find((one) => one.id === id) ?? null;

  /** @param {number} id @returns {Pick<KanbanState, 'focus'>} */
  const focusOn = (id) => ({ focus: { card: id, turn: state.focus.turn + 1 } });

  /**
   * The form of a request. Which hold it lifts, or which run it is about, is settled here, so the form
   * never turns to another when the card does meanwhile: the one that was picked, or else the one the
   * card shows now. What an item says is forgotten before the form that shows it is first drawn. What
   * the machines do is not: until `looked`, the state has it as it was read for something else.
   * @param {import('./kanban-requests.js').Ask} ask
   * @param {number | null} id
   * @param {string} pick
   */
  const openForm = (ask, id, pick) => {
    const about = pick === '' && id !== null ? card(id) : null;
    const read = READ_FOR[ask]?.(id, pick) ?? null;
    if (read !== null) {
      brief.open(read);
    }
    const asked = { ask, id, pick: about === null ? pick : MEANT[ask]?.(about) ?? pick };
    set({ asked, looked: false, refused: null });
    if (ASKS_MACHINE.has(ask)) {
      control.news().then(() => {
        if (state.asked === asked) {
          set({ looked: true });
        }
      });
    }
  };

  /**
   * Sends a change. When the item says something else than the person read, what it says now is read
   * for them.
   * @param {import('./kanban-gateway.js').Change} change
   */
  const deliver = async (change) => {
    const answer = await gateway.send(change);
    if (answer.kind === 'refused' && answer.code === ITEM_CHANGED) {
      brief.again();
    }
    return answer;
  };

  const remarks = createRemarkBox({ storage, redraw: () => set({}) });

  const uploads = createUploads({
    upload: gateway.upload,
    discard: (item, file) => gateway.send(discardOf(item, file)),
    newKey,
    now,
    readBack: () => reads.all(),
    nameOf: (item) => nameIn(state.board?.cards ?? [], String(item)),
    say,
    redraw: () => set({}),
    onSignedOut: signedOut,
  });

  const requests = createSending({
    deliver,
    readBack,
    namesNow: () => {
      const cards = state.board?.cards ?? [];
      return (id) => nameIn(cards, id);
    },
    files: uploads,
    newKey,
    say,
    redraw: () => set({}),
    onSignedOut: signedOut,
  });
  const remarkSending = createRemarkSending({ box: remarks, send: requests.send, newKey, redraw: () => set({}) });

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
      if (stream === 'ended') {
        signedOut();
      } else if (state.stream !== 'ended') {
        set({ stream });
      }
    },

    /** Shows what the address names, after the browser went back or forward. */
    showAddress() {
      const { filter, layout, spot } = placeOf(address.href());
      if (addressOf({ filter, layout, spot }) === addressOf({ filter, layout, spot: spotOf(state.opened) })) {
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
      address.push(addressOf({ ...state, spot }));
      show(spot);
      return reads.item(item);
    },

    /** Closes the window and gives the focus back to the item's card. */
    close() {
      const { opened } = state;
      if (opened !== null) {
        address.push(addressOf({ ...state, spot: null }));
        show(null, focusOn(opened.id));
      }
    },

    /** Reads the steps that come before the first one shown. */
    readOlderSteps() {
      reads.olderSteps();
    },

    /** Reads the steps that came since the last one shown, at once. */
    readNewSteps() {
      reads.newSteps();
    },

    /** Reads once more what the run in the window changed. */
    readChanges() {
      reads.changesAgain();
    },

    /** Reads once more what the reviewers of the run in the window said. */
    readReviewers() {
      reads.reviewersAgain();
    },

    /** The remarks on what runs changed that are not sent yet. */
    remarks,

    /** Saying them to the agents. */
    remarkSending,

    /** Reads at once what is not read while nobody can see the page: the steps and the machines. */
    seenAgain() {
      reads.newSteps();
      control.news();
    },

    /** @param {Partial<import('./kanban-filter.js').Filter>} change */
    narrow(change) {
      const filter = { ...state.filter, ...change };
      address.replace(addressOf({ ...state, filter, spot: spotOf(state.opened) }));
      set({ filter });
    },

    /**
     * Lays the cards out in another way. Going from the columns to the list, or back, is a step the
     * browser can take back; other groups or another order of the same list are not.
     * @param {Partial<import('./kanban-list.js').Layout>} change
     */
    arrange(change) {
      const layout = { ...state.layout, ...change };
      const path = addressOf({ filter: state.filter, layout, spot: spotOf(state.opened) });
      if (layout.view === state.layout.view) {
        address.replace(path);
      } else {
        address.push(path);
      }
      set({ layout });
    },

    /**
     * Opens the form of a request.
     * @param {import('./kanban-requests.js').Ask} ask
     * @param {number | null} id
     * @param {string} [pick]
     */
    ask(ask, id, pick = '') {
      openForm(ask, id, pick);
    },

    /** Closes the form and gives the focus back to the card it was about, or that a new item was started from. */
    dismiss() {
      const id = state.asked?.id ?? startedFrom(state.asked?.pick ?? '');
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
        openForm(plan.request, id, plan.request === 'reorder' ? place : '');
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

    /** The files a person adds to an item itself. */
    attachingTo: uploads.ofItem,
    attaching: requests.attaching,

    /**
     * What a text file holds; nothing once `signal` gives the read up.
     * @param {string} href
     * @param {AbortSignal} signal
     * @returns {Promise<string | null>} `null` when it cannot be read
     */
    async readText(href, signal) {
      const answer = await gateway.text(href, signal);
      if (answer.kind === 'signed-out') {
        signedOut();
      }
      return answer.kind === 'ok' ? answer.value : null;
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
      const answered = form === sender || (form?.pick === '' && form.id !== null) || form?.pick === pickedIn(ask, filled);
      if (sent.kind === 'done' && form?.ask === ask && form.id === (subject?.id ?? null) && answered) {
        set({ asked: null, ...focusOn(subject?.id ?? createdItem(sent.body)) });
      }
      return sent;
    },

    /** Stops every read under way. */
    stop() {
      reads.stop();
      control.stop();
      brief.stop();
      uploads.stop();
      listeners.clear();
      if (saying !== null) {
        timer.clear(saying.handle);
      }
    },
  };
}
