// @ts-check
/**
 * What the page of the agents shows: the agents, made from the board as last read, with what the
 * viewer's machines say of their runs, and what each agent of the viewer does now, from the steps of
 * its run. Nobody reads the steps of another member's.
 */

import { crewOf } from './agents-crew.js';
import { hasOwnRunAtWork } from './kanban-cards.js';
import { NOTHING_READ } from './kanban-changes-feed.js';
import { withTending } from './kanban-control.js';
import { openControlFeed } from './kanban-control-feed.js';
import { openFeed } from './kanban-feed.js';
import { createReads } from './kanban-reads.js';
import { hasAgentAtWork } from './kanban-runs.js';

/** @typedef {import('./agents-crew.js').Agent} Agent */
/** @typedef {import('./kanban-cards.js').Board} Board */
/** @typedef {import('./kanban-feed.js').FeedState} FeedState */

/**
 * @typedef {object} AgentsState
 * @property {Board | null} board `null` until it is read
 * @property {boolean} failed whether the last read of it failed
 * @property {import('./live-stream.js').StreamState} stream
 * @property {Date | null} readAt when the board was read last
 * @property {readonly Agent[]} crew
 * @property {ReadonlyMap<string, FeedState>} feeds the steps of the viewer's runs with an agent at
 *   work, by run
 */

/**
 * @template H
 * @typedef {object} AgentsDeps
 * @property {Pick<import('./kanban-gateway.js').KanbanGateway, 'board' | 'item' | 'steps' | 'changes' | 'reviewers' | 'control'>} gateway
 * @property {import('./coalesce.js').Timer<H>} timer
 * @property {() => boolean} hidden whether nobody can see the page
 * @property {() => Date} now
 * @property {() => void} onSignedOut
 */

/** @typedef {ReturnType<typeof createAgents>} Agents */

/** The runs of the viewer whose agent is at work. @param {readonly Agent[]} crew @returns {ReadonlySet<string>} */
const watchedOf = (crew) => new Set(crew.flatMap(({ mine, silent, run }) => (
  mine && !silent && run !== null && hasAgentAtWork(run.standing, run.tended) ? [run.run] : []
)));

/**
 * @template H
 * @param {AgentsDeps<H>} deps
 */
export function createAgents({ gateway, timer, hidden, now, onSignedOut }) {
  /** @type {AgentsState} */
  let state = { board: null, failed: false, stream: 'live', readAt: null, crew: [], feeds: new Map() };
  /** @type {Set<() => void>} */
  const listeners = new Set();
  /** @type {Map<string, import('./kanban-feed.js').Feed>} */
  const feeds = new Map();

  /** @param {Partial<AgentsState>} change */
  const set = (change) => {
    state = { ...state, ...change };
    listeners.forEach((listener) => listener());
  };

  const tellSteps = () => set({ feeds: new Map([...feeds].map(([run, feed]) => [run, feed.state()])) });

  /** @param {(run: string) => boolean} which */
  const leave = (which) => {
    for (const [run, feed] of feeds) {
      if (which(run)) {
        feed.stop();
        feeds.delete(run);
      }
    }
  };

  /** The page is told once, whichever of the reads under way finds it first. */
  const signedOut = () => {
    if (state.stream !== 'ended') {
      leave(() => true);
      control.stop();
      set({ stream: 'ended', feeds: new Map() });
      onSignedOut();
    }
  };

  /** Shows a board, and reads the steps of those of its runs that are the viewer's and at work. @param {Board} board */
  const show = (board) => {
    const cards = withTending(board.cards, control.state());
    set({ board: { ...board, cards }, crew: crewOf(cards, state.crew) });
    control.wake();
    const watched = watchedOf(state.crew);
    leave((run) => !watched.has(run));
    for (const run of watched) {
      if (!feeds.has(run)) {
        feeds.set(run, openFeed({ read: gateway.steps, timer, hidden, onChange: tellSteps, onSignedOut: signedOut }, { run, helper: null }));
      }
    }
    tellSteps();
  };

  const control = openControlFeed({
    read: gateway.control,
    timer,
    hidden,
    held: () => false,
    works: () => state.board?.cards.some(hasOwnRunAtWork) ?? false,
    onChange: () => {
      if (state.board !== null) {
        show(state.board);
      }
    },
    onSignedOut: signedOut,
  });

  const reads = createReads({
    read: gateway,
    timer,
    hidden,
    state: () => ({ board: state.board, failed: state.failed, opened: null, feed: null, changes: NOTHING_READ, reviewers: NOTHING_READ }),
    set: ({ board = null, failed = false }) => {
      if (board !== null) {
        set({ readAt: now(), failed: false });
        show(board);
      } else {
        set({ failed });
      }
    },
    onSignedOut: signedOut,
  });

  return {
    state: () => state,

    /** @param {() => void} listener @returns {() => void} */
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },

    /** Reads the board again, and beside it what the machines do. */
    refresh() {
      control.news();
      return reads.all();
    },

    /** Shows how the page's event stream stands; a session it finds ended is over for the page too. @param {import('./live-stream.js').StreamState} stream */
    follow(stream) {
      if (stream === 'ended') {
        signedOut();
      } else if (state.stream !== 'ended') {
        set({ stream });
      }
    },

    /** Reads at once what is not read while nobody can see the page: the steps and the machines. */
    seenAgain() {
      feeds.forEach((feed) => feed.news());
      control.news();
    },

    /** Stops every read under way. */
    stop() {
      reads.stop();
      control.stop();
      leave(() => true);
      listeners.clear();
    },
  };
}
