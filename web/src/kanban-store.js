// @ts-check
/**
 * What the board shows, put together of its parts: the board and the open item as last read, where on
 * it the person is, the form they asked for, the steps of the run they look at and what it changed,
 * their remarks on that, and what their machines do for the board. Every change goes to the server and
 * the board is read again; nothing is shown as done before the server says so. The machines are read
 * apart from the board, so a fault of theirs leaves it as it is.
 */

import { ASKS_MACHINE, OF_STEPS } from './kanban-asked.js';
import { createBrief } from './kanban-brief.js';
import { hasOwnRunAtWork } from './kanban-whose.js';
import { withTending } from './kanban-control.js';
import { openControlFeed } from './kanban-control-feed.js';
import { nameIn } from './kanban-find-item.js';
import { createConflicts } from './kanban-conflicts.js';
import { createDeletion } from './kanban-delete-work.js';
import { machineAsker } from './kanban-machine.js';
import { createMarks, kept } from './kanban-marks.js';
import { createOpenForm } from './kanban-open-form.js';
import { ITEM_CHANGED } from './kanban-outcomes.js';
import { createPlace } from './kanban-place.js';
import { createReads } from './kanban-reads.js';
import { createRemarkBox } from './kanban-remark-box.js';
import { createRemarkSending } from './kanban-remark-sending.js';
import { runWays } from './kanban-run-ways.js';
import { createSaid } from './kanban-said.js';
import { createSending } from './kanban-sending.js';
import { createStartsDesk } from './kanban-starts-desk.js';
import { firstState } from './kanban-state.js';
import { createTogether } from './kanban-together-sending.js';
import { createUploads } from './kanban-uploads.js';
import { createSeen } from './run-seen.js';

/** @typedef {import('./kanban-state.js').KanbanState} KanbanState */

/**
 * @template H
 * @typedef {object} StoreDeps
 * @property {import('./kanban-gateway.js').KanbanGateway} gateway
 * @property {import('./kanban-place.js').Address} address
 * @property {import('./coalesce.js').Timer<H>} timer
 * @property {() => boolean} hidden whether nobody can see the page
 * @property {(machine: string | null) => boolean} opensFiles whether the person opens the files on a machine of
 *   that id in an editor from here
 * @property {() => import('./kanban-hidden-columns.js').Hidden} hiddenColumns the columns the person keeps off the board
 * @property {() => import('./kanban-hidden-parts.js').Hidden} hiddenParts what of the cards the person does without
 * @property {() => string} newKey a name nobody else gives to a sending
 * @property {() => import('./tab-keep.js').Texts} storage where the tab keeps things
 * @property {() => Date} now
 * @property {(isRead: boolean) => void} onRead told whether the board shown could be read
 * @property {() => void} onSignedOut
 */

/** @typedef {ReturnType<typeof createKanban>} Kanban */

/**
 * @template H
 * @param {StoreDeps<H>} deps
 */
export function createKanban({ gateway, address, timer, hidden, opensFiles, hiddenColumns, hiddenParts, newKey, storage, now, onRead, onSignedOut }) {
  const control = openControlFeed({
    read: gateway.control,
    timer,
    hidden,
    held: () => state.asked !== null && ASKS_MACHINE.has(state.asked.ask),
    works: () => state.board?.cards.some(hasOwnRunAtWork) ?? false,
    onChange: () => set({ control: control.state(), board: state.board === null ? null : tended(state.board) }),
    onSignedOut: () => signedOut(),
  });

  let state = firstState({ href: address.href(), hidden: hiddenColumns(), hiddenParts: hiddenParts(), control: control.state() });
  /** @type {Set<() => void>} */
  const listeners = new Set();

  /** @param {Partial<KanbanState>} change */
  const set = (change) => {
    state = { ...state, ...change };
    if (change.board || change.filter || change.layout || change.hidden || change.hiddenParts) {
      state = { ...state, marks: kept(state) };
    }
    if (change.board) {
      control.wake();
    }
    if (change.board || change.opened) {
      seen.look(state);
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
    if (state.isOver) {
      return;
    }
    reads.run.stop();
    control.stop();
    set({ isOver: true });
    onSignedOut();
  };

  const seen = createSeen({ send: gateway.send, hidden, onSignedOut: signedOut });

  const said = createSaid({ timer, show: (words) => set({ said: words }) });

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
    opensFiles,
    isRemarkedOn: (run) => remarks.isOnStory(run),
    onCommit: (run, commit) => remarks.date(run, commit),
    state: () => state,
    set,
    onRead,
    onSignedOut: signedOut,
  });

  const brief = createBrief({ read: gateway.item, onChange: (read) => set({ brief: read }), onSignedOut: signedOut });

  const starts = createStartsDesk({
    send: gateway.send,
    read: gateway.starts,
    timer,
    // The form asks and leaves while it is being drawn, and the page is drawn anew at every change.
    onChange: () => queueMicrotask(() => set({ starts: starts.known() })),
    onSignedOut: () => signedOut(),
  });

  const asked = { ask: machineAsker({ gateway, timer, hidden }), timer, hidden, onSignedOut: () => signedOut() };
  const conflicts = createConflicts({
    ...asked,
    // The window asks no more while it is being drawn, and the page is drawn anew at every change.
    onChange: () => queueMicrotask(() => set({ conflicts: conflicts.known() })),
  });
  const deletion = createDeletion({ ...asked, onChange: () => set({ deletion: deletion.known() }), say: said.say });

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
      await reads.run.feed()?.news();
      return;
    }
    const machines = control.news();
    await Promise.all([reads.all(), ...(ASKS_MACHINE.has(ask) || ask === 'withdraw' ? [machines] : [])]);
  };

  /** @param {number} id @returns {import('./kanban-cards.js').Card | null} */
  const card = (id) => state.board?.cards.find((one) => one.id === id) ?? null;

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

  const remarks = createRemarkBox({
    storage,
    redraw: () => {
      set({});
      reads.run.watch();
    },
  });

  const uploads = createUploads({
    upload: gateway.upload,
    send: gateway.send,
    newKey,
    now,
    readBack: () => reads.all(),
    nameOf: (item) => nameIn(state.board?.cards ?? [], String(item)),
    say: said.say,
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
    storage,
    say: said.say,
    redraw: () => set({}),
    onSignedOut: signedOut,
  });
  const remarkSending = createRemarkSending({ box: remarks, send: requests.send, newKey, redraw: () => set({}) });

  const marking = createMarks({ state: () => state, set });
  const together = createTogether({
    state: () => state,
    set,
    deliver,
    refresh,
    unmark: marking.unmark,
    newKey,
    say: said.say,
    onSignedOut: signedOut,
  });

  const place = createPlace({ address, state: () => state, set, reads });
  const form = createOpenForm({
    state: () => state,
    set,
    card,
    readMachines: control.news,
    readBrief: brief.open,
    send: requests.send,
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
    say: said.say,
    ...place,
    ...form,
    ...marking,
    ...together,
    ...runWays(reads.run),

    /** Ends with a session that the page found ended. */
    end: signedOut,

    /** The person chose something else to keep off the board. */
    hidingChosen() {
      set({ hidden: hiddenColumns(), hiddenParts: hiddenParts() });
    },

    /** Asking a machine what a run can begin from there. */
    starts,

    /** Asking which files of a run's pull request conflict. */
    conflicts,

    /** Deleting what a run left on its machine. */
    deletion,

    /** The remarks on what runs changed that are not sent yet. */
    remarks,

    /** Saying them to the agents. */
    remarkSending,

    /**
     * Reads at once what is not read while nobody can see the page, the steps and the machines, and tells
     * that the run in the window is seen now.
     */
    seenAgain() {
      seen.look(state);
      reads.run.feed()?.news();
      control.news();
    },

    /** The files a person adds to an item itself. */
    attachingTo: uploads.ofItem,
    attaching: requests.attaching,

    /**
     * What the branches of an item affect, each at one of `revisions` or at its newest published one.
     * @param {number} item
     * @param {readonly string[]} revisions
     * @param {AbortSignal} signal
     */
    async readImpact(item, revisions, signal) {
      const answer = await gateway.impact(item, revisions, signal);
      if (answer.kind === 'signed-out') {
        signedOut();
      }
      return answer;
    },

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
    left: requests.left,
    filesGone: requests.filesGone,
    unmade: requests.unmade,
    keep: requests.keep,
    forget: requests.forget,

    /** Stops every read under way. */
    stop() {
      reads.stop();
      control.stop();
      brief.stop();
      starts.leave();
      conflicts.leave();
      deletion.close();
      uploads.stop();
      listeners.clear();
      said.stop();
    },
  };
}
