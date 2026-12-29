// @ts-check
/**
 * The steps of a run while somebody looks at them: the latest ones first, older ones when they are
 * asked for, and what the agent does meanwhile, read again and again. A run at work is asked often,
 * and one with nothing new more and more seldom. The last steps of a run may come after its end, so
 * one that is over is asked until the wait for something new is at its longest. None is asked while
 * the page is hidden.
 */

/** @typedef {import('./kanban-steps.js').Step} Step */
/** @typedef {import('./kanban-steps.js').StepPage} StepPage */

/** How long after an answer with something new the next is asked for, in milliseconds. */
const SOON_MS = 2000;

/** The longest wait between two reads, in milliseconds. */
const SELDOM_MS = 10_000;

/** How much longer each wait is than the one before, while nothing is new. */
const SLOWER = 1.5;

/** Whose steps are read. @typedef {Pick<import('./kanban-paths.js').RunPart, 'run' | 'session' | 'helper'>} Whose */

/**
 * Which steps a read asks for: the latest ones when it names no number.
 * @typedef {{ after?: number, before?: number }} Side
 */

/**
 * @typedef {object} FeedState
 * @property {'reading' | 'shown' | 'missing' | 'failed'} status `failed` when the last read did, also
 *   while steps read before stay shown
 * @property {boolean} isRead whether any read told what there is
 * @property {readonly Step[]} steps by their numbers, with none missing between two
 * @property {boolean} older whether there are steps before the first one
 * @property {boolean} readingOlder
 * @property {readonly import('./kanban-steps.js').Helper[]} helpers
 * @property {boolean} full whether the run did more than is kept of one
 * @property {boolean} removed whether it had steps that are no longer kept
 * @property {import('./kanban-steps.js').WaitingWords | null} words what waits to be heard by the agent
 * @property {number | null} changed how many times the run told what it changed, when any of that is kept
 */

/**
 * @template H
 * @typedef {object} FeedDeps
 * @property {(whose: Whose, side: Side, signal: AbortSignal) => Promise<import('./kanban-gateway.js').ReadOutcome<StepPage>>} read
 * @property {import('./coalesce.js').Timer<H>} timer
 * @property {() => boolean} hidden whether nobody can see the page
 * @property {() => void} onChange
 * @property {() => void} onSignedOut
 */

/**
 * @typedef {object} Feed
 * @property {Whose} whose
 * @property {() => FeedState} state
 * @property {() => Promise<void>} news reads what is new at once, also of a run that was over; done
 *   once a read that began after it was asked for has ended, or none will
 * @property {() => void} readOlder
 * @property {() => void} stop
 */

/** @type {Readonly<FeedState>} */
const NOTHING_YET = Object.freeze({
  status: 'reading',
  isRead: false,
  steps: [],
  older: false,
  readingOlder: false,
  helpers: [],
  full: false,
  removed: false,
  words: null,
  changed: null,
});

/**
 * Whether what waits to be heard is another than before, or is taken by now.
 * @param {FeedState['words']} words
 * @param {FeedState['words']} before
 */
const areOthers = (words, before) => words?.key !== before?.key || words?.taken !== before?.taken;

/**
 * Reads the steps of `whose` until it is stopped.
 * @template H
 * @param {FeedDeps<H>} deps
 * @param {Whose} whose
 * @returns {Feed}
 */
export function openFeed({ read, timer, hidden, onChange, onSignedOut }, whose) {
  const stopped = new AbortController();
  const { signal } = stopped;
  /** @type {FeedState} */
  let state = NOTHING_YET;
  /** @type {{ handle: H } | null} */
  let next = null;
  let wait = SOON_MS;
  let over = false;
  let asking = false;
  let askAgain = false;
  /** Who waits for the next read to end. @type {(() => void)[]} */
  let awaiting = [];

  const tellAwaiting = () => {
    const told = awaiting;
    awaiting = [];
    told.forEach((tell) => tell());
  };

  /** @param {Partial<FeedState>} change */
  const set = (change) => {
    state = { ...state, ...change };
    onChange();
  };

  /**
   * One read; what does not come of it is settled here.
   * @param {Side} side
   * @returns {Promise<StepPage | null>}
   */
  const page = async (side) => {
    const answer = await read(whose, side, signal);
    if (signal.aborted) {
      return null;
    }
    if (answer.kind === 'signed-out') {
      stopped.abort();
      onSignedOut();
      return null;
    }
    if (answer.kind === 'missing') {
      stopped.abort();
      set({ ...NOTHING_YET, status: 'missing' });
      return null;
    }
    if (answer.kind === 'failed') {
      if (state.status !== 'failed') {
        set({ status: 'failed' });
      }
      return null;
    }
    return answer.value;
  };

  /** @param {number} ms */
  const later = (ms) => {
    next = { handle: timer.set(() => {
      next = null;
      ask();
    }, ms) };
  };

  /** Reads what is new, and says how long to wait until the next read; `null` when none is needed. */
  const readNews = async () => {
    const last = state.steps.at(-1);
    const news = await page(last === undefined ? {} : { after: last.seq });
    if (signal.aborted) {
      return null;
    }
    if (news === null) {
      return SELDOM_MS;
    }
    const { steps, more, helpers, ended, full, removed, words, changed } = news;
    const isNew = steps.length > 0 || state.status !== 'shown' || helpers.length !== state.helpers.length
      || helpers.some(({ end }, at) => end !== state.helpers[at]?.end) || full !== state.full || removed !== state.removed || areOthers(words, state.words)
      || changed !== state.changed;
    if (isNew) {
      set({
        status: 'shown',
        isRead: true,
        steps: removed ? [] : [...state.steps, ...steps],
        older: removed ? false : (last === undefined ? more : state.older),
        helpers,
        full,
        removed,
        words,
        changed,
      });
    }
    if (last !== undefined && more) {
      return 0;
    }
    wait = steps.length > 0 || ended !== over ? SOON_MS : Math.min(wait * SLOWER, SELDOM_MS);
    over = ended;
    return over && wait === SELDOM_MS ? null : wait;
  };

  /** Reads what is new unless it is being read already, or nobody can see it. */
  const ask = () => {
    if (signal.aborted || hidden()) {
      tellAwaiting();
      return;
    }
    if (asking) {
      askAgain = true;
      return;
    }
    asking = true;
    readNews().then((ms) => {
      asking = false;
      if (askAgain && !signal.aborted) {
        askAgain = false;
        ask();
        return;
      }
      tellAwaiting();
      if (!signal.aborted && ms !== null) {
        later(ms);
      }
    }, (error) => {
      asking = false;
      tellAwaiting();
      onStopped(error);
    });
  };

  const readOlder = async () => {
    const first = state.steps[0];
    if (first === undefined || !state.older || state.readingOlder || signal.aborted) {
      return;
    }
    set({ readingOlder: true });
    const answer = await page({ before: first.seq });
    if (signal.aborted) {
      return;
    }
    set({
      readingOlder: false,
      ...(answer === null ? {} : { steps: [...answer.steps, ...state.steps], older: answer.more }),
    });
  };

  /** A read that was given up says nothing; any other fault is the page's own. @param {unknown} error */
  const onStopped = (error) => {
    if (!signal.aborted) {
      throw error;
    }
  };

  ask();

  return {
    whose,
    state: () => state,
    news() {
      if (next !== null) {
        timer.clear(next.handle);
        next = null;
      }
      wait = SOON_MS;
      return new Promise((done) => {
        awaiting.push(done);
        ask();
      });
    },
    readOlder() {
      readOlder().catch(onStopped);
    },
    stop() {
      stopped.abort();
      if (next !== null) {
        timer.clear(next.handle);
      }
    },
  };
}
