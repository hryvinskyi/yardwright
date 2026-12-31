// @ts-check
/**
 * Where the work of a run is on its machine, read of the machine once somebody wants to know, and again
 * while a tree is made or removed for them.
 */

import { askInTurns } from './kanban-machine.js';

/** @typedef {import('./kanban-machine-answer.js').Trees} Trees */

/**
 * @typedef {object} TreesState
 * @property {'unasked' | 'reading' | 'shown' | import('./kanban-machine.js').Problem} status how the last
 *   ask went; what was told before a problem stays
 * @property {string | null} says why the server refused it
 * @property {Trees | null} trees
 */

/** @type {Readonly<TreesState>} */
export const NOT_ASKED = Object.freeze({ status: 'unasked', says: null, trees: null });

/**
 * The problems after which the same is not wanted still: the machine was asked nothing, or, where the session
 * was `cut-off`, hears of the ask although nobody reads its answer. A server that is busy takes the same ask later.
 * @type {ReadonlySet<import('./kanban-machine.js').Problem>}
 */
const SETTLED = new Set(/** @type {const} */ (['nobody', 'missing', 'refused', 'signed-out', 'cut-off']));

/** How long after an answer a tree that is made or removed is asked about again, in milliseconds. */
const SOON_MS = 1000;

/** How long after an answer the tree the run works in is asked about again: it goes with the run's work. */
const SELDOM_MS = 10_000;

/** How long a tree to be made or removed is wanted still after an ask for it came to nothing, in milliseconds. */
const LAPSES_MS = 60_000;

/** How a tree stands while its machine is at it. @type {ReadonlySet<Trees['opened']['standing']>} */
const ON_ITS_WAY = new Set(/** @type {const} */ (['opening', 'closing']));

/**
 * The tree in which the files of a run are as its changes up to the commit `head` show them: the one the
 * run works in, or the one that is there for its owner while it is at that commit.
 * @param {Trees | null} trees
 * @param {string | null} head `null` while the changes are not read
 * @returns {{ path: string | null, elsewhere: string | null }} `elsewhere` is the commit of the owner's
 *   tree when that is another one
 */
export function treeAt(trees, head) {
  const own = trees?.own ?? null;
  if (own !== null || trees?.opened.standing !== 'open' || head === null) {
    return { path: own, elsewhere: null };
  }
  const { path, at } = trees.opened;
  return at === head ? { path, elsewhere: null } : { path: null, elsewhere: at };
}

/** How long after they were told the trees are asked about again; `null` for not by itself. @param {Trees} trees */
const waitAfter = ({ own, opened }) => {
  if (ON_ITS_WAY.has(opened.standing)) {
    return SOON_MS;
  }
  return own === null ? null : SELDOM_MS;
};

/**
 * @template H
 * @param {{
 *   ask: import('./kanban-machine.js').Ask,
 *   timer: import('./coalesce.js').Timer<H>,
 *   hidden: () => boolean,
 *   onChange: (state: TreesState) => void,
 *   onSignedOut: () => void,
 * }} deps
 * @param {string} run
 */
export function openTrees({ onChange, ...deps }, run) {
  /** @type {TreesState} */
  let state = NOT_ASKED;
  /** @typedef {'trees' | 'open_tree' | 'close_tree'} Wanted */
  /** What the machine is asked next. @type {Wanted} */
  let want = 'trees';
  /** What it was asked last. @type {Wanted} */
  let asked = want;
  /** @type {{ handle: H } | null} */
  let lapse = null;

  /**
   * Has the machine asked for the same again after an ask came to nothing. A tree is made or removed
   * so only for a while: later there may be another one, and whoever only looks wants nothing of it.
   */
  const wantStill = () => {
    want = asked;
    lapse = {
      handle: deps.timer.set(() => {
        lapse = null;
        want = 'trees';
      }, LAPSES_MS),
    };
  };

  /** @param {Partial<TreesState>} change */
  const set = (change) => {
    state = { ...state, ...change };
    onChange(state);
  };

  const turns = askInTurns(deps, run, {
    wanted: () => {
      if (lapse !== null) {
        deps.timer.clear(lapse.handle);
        lapse = null;
      }
      asked = want;
      // The machine hears of an ask also when nobody waits for its answer any more, so what follows
      // only looks how far it is.
      want = 'trees';
      return { want: asked };
    },
    take: (answer) => {
      if (answer.kind !== 'trees') {
        set({ status: 'failed', says: null });
        return null;
      }
      set({ status: 'shown', says: null, trees: answer.trees });
      return waitAfter(answer.trees);
    },
    fail: (status, says) => {
      if (!SETTLED.has(status)) {
        wantStill();
      }
      set({ status, says });
    },
  });

  /** @param {Wanted} [wanted] without one what is wanted still, or how it stands */
  const ask = (wanted = want) => {
    want = wanted;
    set({ status: 'reading', says: null });
    turns.now();
  };

  return {
    run,

    /** Has it told. */
    look: () => ask(),

    /** Has it told again if it was. */
    again() {
      if (state.status !== 'unasked') {
        ask();
      }
    },

    /** Has a tree made for the owner, or prepared once more. */
    open: () => ask('open_tree'),

    /** Has the tree removed that was made for the owner. */
    close: () => ask('close_tree'),

    /** Asks nothing until somebody wants to know again. */
    stop: turns.stop,
  };
}
