// @ts-check
/**
 * What the list of the runs shows: the runs as last read, at the place the page's address names. While the
 * office is in sight only the number of the runs that are new to the viewer is read. What a member keeps of
 * their runs is told by no event, so the list is read again whenever the page is in sight once more: it may
 * have changed in another tab.
 */

import { FIRST, addressOf, placeOf } from './agents-place.js';
import { coalesce } from './coalesce.js';
import { inOrder } from './in-order.js';
import { NOBODY_ASKED } from './kanban-ask-desk.js';
import { NOT_KNOWN } from './kanban-control.js';
import { openControlFeed } from './kanban-control-feed.js';
import { createDeletion } from './kanban-delete-work.js';
import { machineAsker } from './kanban-machine.js';
import { isAtWork } from './kanban-runs.js';
import { createSaid } from './kanban-said.js';
import { createRunChanges } from './run-changes.js';
import { MOST, PAGE } from './run-list.js';

/** @typedef {import('./agents-place.js').Place} Place */

/** How long after a letter the list is read, in milliseconds. */
const TYPING_MS = 250;

/** What the office asks for: the number alone, which every answer tells. */
const NUMBER_ONLY = Object.freeze({ place: FIRST, limit: 1 });

/**
 * @typedef {object} RunsState
 * @property {Place} place
 * @property {number} limit how many runs are asked for
 * @property {import('./run-list.js').RunList | null} list `null` until it is read
 * @property {boolean} current whether the list is of this place, and not yet of the one before it
 * @property {boolean} failed whether the last read of this place failed
 * @property {number} unseen how many of the viewer's runs are new to them
 * @property {boolean} isOver whether the session has ended
 * @property {import('./kanban-control.js').Known} control what the viewer's machines do
 * @property {import('./run-changes.js').Naming | null} naming the form of a run's name, while one is open
 * @property {ReturnType<ReturnType<typeof createDeletion>['known']>} deletion the dialog that deletes the work of a run
 * @property {string} said what became of the last change
 */

/** @typedef {ReturnType<typeof createRuns>} Runs */

/**
 * @template H
 * @param {object} deps
 * @param {Pick<import('./kanban-gateway.js').KanbanGateway, 'runs' | 'control' | 'send' | 'answer'>} deps.gateway
 * @param {import('./kanban-place.js').Address} deps.address
 * @param {import('./coalesce.js').Timer<H>} deps.timer
 * @param {() => boolean} deps.hidden whether nobody can see the page
 * @param {(isRead: boolean) => void} deps.onRead told whether the list shown could be read
 * @param {() => void} deps.onSignedOut
 * @param {(error: unknown) => void} deps.onError told of what no answer of the server explains
 */
export function createRuns({ gateway, address, timer, hidden, onRead, onSignedOut, onError }) {
  /** @type {RunsState} */
  let state = {
    place: placeOf(address.href()),
    limit: PAGE,
    list: null,
    current: false,
    failed: false,
    unseen: 0,
    isOver: false,
    control: NOT_KNOWN,
    naming: null,
    deletion: { of: null, told: NOBODY_ASKED },
    said: '',
  };
  /** @type {Set<() => void>} */
  const listeners = new Set();
  const stopped = new AbortController();
  const order = inOrder();

  /** @param {Partial<RunsState>} change */
  const set = (change) => {
    state = { ...state, ...change };
    listeners.forEach((listener) => listener());
  };

  const isList = () => state.place.view === 'runs';

  /** The page is told once, whichever of the requests under way finds it first. */
  const signedOut = () => {
    if (!state.isOver) {
      typing.cancel();
      control.stop();
      set({ isOver: true });
      onSignedOut();
    }
  };

  /** Reads what the page shows at its place. An answer that is not of that place any more tells the number alone. */
  const readNow = async () => {
    const { place, limit } = state;
    const turn = order.begin();
    const answer = await gateway.runs(isList() ? { place, limit } : NUMBER_ONLY, stopped.signal);
    const isAsked = state.place === place;
    if (turn.isLate()) {
      return;
    }
    if (answer.kind === 'signed-out') {
      signedOut();
    } else if (answer.kind !== 'ok') {
      if (isAsked && isList()) {
        set({ failed: true });
        if (state.current) {
          onRead(false);
        }
      }
    } else {
      turn.isShown();
      const { value: list } = answer;
      if (isAsked && isList()) {
        set({ list, current: true, failed: false, unseen: list.unseen });
        onRead(true);
        control.wake();
      } else {
        set({ unseen: list.unseen });
      }
    }
  };

  /** Reads it, unless the session is over or the page is left. It never fails: `onError` is told. */
  const read = async () => {
    if (state.isOver) {
      return;
    }
    try {
      await readNow();
    } catch (error) {
      if (!stopped.signal.aborted) {
        onError(error);
      }
    }
  };

  const typing = coalesce({ windowMs: TYPING_MS, timer, run: read });

  const control = openControlFeed({
    read: gateway.control,
    timer,
    hidden: () => hidden() || !isList(),
    held: () => false,
    works: () => state.list?.runs.some(({ mine, standing }) => mine && isAtWork(standing)) ?? false,
    onChange: () => set({ control: control.state() }),
    onSignedOut: signedOut,
  });

  const said = createSaid({ timer, show: (words) => set({ said: words }) });

  const deletion = createDeletion({
    ask: machineAsker({ gateway, timer, hidden }),
    timer,
    hidden,
    onChange: () => set({ deletion: deletion.known() }),
    onSignedOut: signedOut,
    say: said.say,
  });

  /** Goes to a place of the page, from its first runs on. @param {Place} place */
  const goTo = (place) => {
    const before = addressOf({ ...state.place, view: 'runs' });
    const isSame = addressOf({ ...place, view: 'runs' }) === before;
    deletion.close();
    set({ place, naming: null, failed: false, ...(isSame ? {} : { limit: PAGE, current: false }) });
  };

  const changes = createRunChanges({
    send: gateway.send,
    form: { now: () => state.naming, set: (naming) => set({ naming }) },
    say: said.say,
    read,
    onSignedOut: signedOut,
    onError,
  });

  return {
    ...changes,

    state: () => state,

    /** @param {() => void} listener @returns {() => void} */
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },

    /** Deleting what a run left on its machine. */
    deletion,

    /** Reads the list again, and beside it what the machines do. */
    refresh() {
      control.news();
      return read();
    },

    /** Shows what the address names, after the browser went back or forward. */
    showAddress: () => goTo(placeOf(address.href())),

    /** Turns to the other view, which the browser can take back. @param {Place['view']} view */
    turnTo(view) {
      if (view !== state.place.view) {
        const place = { ...state.place, view };
        address.push(addressOf(place));
        goTo(place);
      }
    },

    /** Shows other runs, or the same in another order. @param {Partial<Omit<Place, 'view'>>} change */
    narrow(change) {
      const place = { ...state.place, ...change };
      address.replace(addressOf(place));
      goTo(place);
      if (change.q !== undefined && change.q !== '') {
        typing.request();
        return;
      }
      typing.cancel();
      read();
    },

    /** Shows more runs of the same list. */
    more() {
      set({ limit: Math.min(state.limit + PAGE, MOST) });
      read();
    },

    /** Ends with a session that the page found ended. */
    end: signedOut,

    /** Stops every read under way. */
    stop() {
      deletion.close();
      stopped.abort();
      typing.cancel();
      control.stop();
      said.stop();
      listeners.clear();
    },
  };
}
