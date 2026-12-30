// @ts-check
/**
 * What the board shows, put together of its parts: the board and the open item as last read, where on
 * it the person is, the form they asked for, the steps of the run they look at and what it changed,
 * their remarks on that, and what their machines do for the board. Every change goes to the server and
 * the board is read again; nothing is shown as done before the server says so. The machines are read
 * apart from the board, so a fault of theirs leaves it as it is.
 */

import { ASKS_MACHINE, OF_STEPS } from './kanban-asked.js';
import { UNREAD, createBrief } from './kanban-brief.js';
import { NOBODY_ASKED } from './kanban-ask-desk.js';
import { NOTHING_READ } from './kanban-changes-feed.js';
import { hasOwnRunAtWork } from './kanban-whose.js';
import { withTending } from './kanban-control.js';
import { openControlFeed } from './kanban-control-feed.js';
import { nameIn } from './kanban-find-item.js';
import { createConflicts } from './kanban-conflicts.js';
import { createDeletion } from './kanban-delete-work.js';
import { machineAsker } from './kanban-machine.js';
import { NO_MARKS, createMarks, kept } from './kanban-marks.js';
import { createOpenForm } from './kanban-open-form.js';
import { NOTHING_HEARD } from './kanban-output-feed.js';
import { ITEM_CHANGED } from './kanban-outcomes.js';
import { createPlace, shownFirst } from './kanban-place.js';
import { createReads } from './kanban-reads.js';
import { createRemarkBox } from './kanban-remark-box.js';
import { createRemarkSending } from './kanban-remark-sending.js';
import { createSaid } from './kanban-said.js';
import { createSending } from './kanban-sending.js';
import { NOT_ASKED as NO_STARTS } from './kanban-starts.js';
import { createStartsDesk } from './kanban-starts-desk.js';
import { newestTold } from './kanban-story.js';
import { createTogether } from './kanban-together-sending.js';
import { NOT_ASKED } from './kanban-tree-feed.js';
import { createUploads } from './kanban-uploads.js';
import { createSeen } from './run-seen.js';

/** @typedef {import('./kanban-paths.js').RunPart} RunPart */

/**
 * The item whose window is open: being read, shown, not in this project, or not readable now.
 * @typedef {object} Opened
 * @property {number} id
 * @property {RunPart | null} part what of a run the window shows, or none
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
 * @property {boolean} isOver whether the session has ended
 * @property {import('./kanban-filter.js').Filter} filter
 * @property {import('./kanban-list.js').Layout} layout
 * @property {import('./kanban-hidden-columns.js').Hidden} hidden the columns the person keeps off the board
 * @property {import('./kanban-hidden-parts.js').Hidden} hiddenParts what of the cards the person does without
 * @property {Opened | null} opened
 * @property {import('./kanban-feed.js').FeedState | null} feed the steps of the run in the window;
 *   `null` until the item says that the run is the viewer's
 * @property {import('./kanban-changes-feed.js').Latest<import('./kanban-changes.js').Changes>} changes what the run in the window changed
 * @property {import('./kanban-changes-feed.js').Latest<import('./kanban-reviewers.js').Reviewers>} reviewers what its reviewers said
 * @property {import('./kanban-output-feed.js').OutputsState} outputs what its programs printed
 * @property {import('./kanban-tree-feed.js').TreesState} trees where its work is on its machine
 * @property {import('./kanban-control.js').Known} control what the viewer's machines do for the board
 * @property {Asked | null} asked
 * @property {boolean} looked whether the machines were read since the form that is open asked for them
 * @property {import('./kanban-brief.js').Brief} brief what the item says that the last form of a claim or of a copy shows
 * @property {import('./kanban-starts.js').StartsKnown} starts what a machine says that a run of the open form can begin from
 * @property {ReturnType<ReturnType<typeof createConflicts>['known']>} conflicts which files of a run's pull request conflict, once somebody asked
 * @property {ReturnType<ReturnType<typeof createDeletion>['known']>} deletion the dialog that deletes the work of a run
 * @property {Refused | null} refused
 * @property {import('./kanban-marks.js').Marks} marks the cards a person marked to do one thing with
 * @property {import('./kanban-together-sending.js').Together | null} together the form of what is done with the marked cards
 * @property {string} said the last thing done, for a moment
 * @property {{ card: number, turn: number }} focus the card to give the focus to, once per turn; an
 *   open window keeps it
 */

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

  /** @type {KanbanState} */
  let state = {
    board: null,
    failed: false,
    isOver: false,
    ...shownFirst(address.href()),
    hidden: hiddenColumns(),
    hiddenParts: hiddenParts(),
    feed: null,
    changes: NOTHING_READ,
    reviewers: NOTHING_READ,
    outputs: NOTHING_HEARD,
    trees: NOT_ASKED,
    control: control.state(),
    asked: null,
    looked: false,
    brief: UNREAD,
    starts: NO_STARTS,
    conflicts: NOBODY_ASKED,
    deletion: { of: null, told: NOBODY_ASKED },
    refused: null,
    marks: NO_MARKS,
    together: null,
    said: '',
    focus: { card: 0, turn: 0 },
  };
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
    remarkedOn: () => {
      const run = newestTold(state.opened?.item?.runs ?? []);
      return run?.mine === true && remarks.isOnStory(run.run) ? run.run : null;
    },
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

    /** Ends with a session that the page found ended. */
    end: signedOut,

    /** Reads the steps that come before the first one shown. */
    readOlderSteps() {
      reads.run.feed()?.readOlder();
    },

    /** Reads the steps that came since the last one shown, at once. */
    readNewSteps() {
      reads.run.feed()?.news();
    },

    /** Reads once more what the run in the window changed. */
    readChanges() {
      reads.run.changesAgain();
    },

    /** Reads once more what the reviewers of the run in the window said. */
    readReviewers() {
      reads.run.reviewersAgain();
    },

    /** Reads what was printed before what is shown of an output. */
    readOlderOutput() {
      reads.run.olderOutput();
    },

    /** The person reads above the end of what is shown of an output, or is at it again. @param {boolean} above */
    readsAbove(above) {
      reads.run.readsAbove(above);
    },

    /** The person chose another editor, or none. */
    editorChosen() {
      reads.run.watch();
    },

    /** The person chose something else to keep off the board. */
    hidingChosen() {
      set({ hidden: hiddenColumns(), hiddenParts: hiddenParts() });
    },

    /** The person looks at where the work of the run in the window is from now on, or no more. @param {boolean} looks */
    looksAtFiles(looks) {
      reads.run.looksAtFiles(looks);
    },

    /** Has the machine of the run in the window tell once more where its work is. */
    findTrees() {
      reads.run.trees()?.look();
    },

    /** Has the work of the run in the window opened in a tree for the viewer. */
    openTree() {
      reads.run.trees()?.open();
    },

    /** Has the tree removed that was opened for the viewer. */
    closeTree() {
      reads.run.trees()?.close();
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
