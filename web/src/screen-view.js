// @ts-check
/**
 * A live screen: while events of the kinds the screen names arrive, the page at the address shown
 * is fetched again, and its title and its regions (the rail, the notice over the page, the list, the
 * inspector) are applied, region by region. The screen follows the page's one event stream and hands every
 * event, every resync and the session's end to its subscribers too. A screen that follows no change answers
 * a form: it never asks for the address shown, which only a POST answers, and follows the stream only for the
 * session's end.
 *
 * Each job lives in a module of its own, wired here: the configuration (`screen-config.js`), which
 * changes ask for a refresh and which address a refresh and the change notice use
 * (`change-following.js`), when a refresh runs (`refresh-scheduler.js`), how an answer's regions
 * are applied and held (`region-apply.js`), how a region is swapped (`region-swap.js`), the
 * notices (`page-notices.js`) and the stream's listeners (`stream-listeners.js`). An answer for an
 * address the page no longer shows is dropped and asked for again, one that lands after a newer one is
 * dropped, and an in-place navigation aborts every refresh in flight. When the session is gone, the page's
 * session-ended notice shows and nothing is fetched any more.
 */

import { answerStillWanted } from './answer-address.js';
import { asksItsAddress, isRelevant, reloadAddress } from './change-following.js';
import { inOrder } from './in-order.js';
import { follow } from './live-stream.js';
import { pageNotices } from './page-notices.js';
import { PAGE_TIMER } from './page-timer.js';
import { scheduleRefreshes } from './refresh-scheduler.js';
import { regionApplier } from './region-apply.js';
import { findRegion } from './region-on-page.js';
import { swapKeepingPlace } from './region-swap.js';
import { parseScreenConfig } from './screen-config.js';
import { streamListeners } from './stream-listeners.js';

export { answerStillWanted };

/** How long the events of one burst are gathered before one refresh, in milliseconds. */
const BURST_MS = 500;

/** The regions a refresh asks for, those the page has. */
const SCREEN_REGIONS = Object.freeze(['rail', 'standing', 'list', 'inspector']);

/** @typedef {import('./stream-listeners.js').StreamListener} StreamListener */

/**
 * What a live screen is given.
 * @typedef {object} ScreenDeps
 * @property {import('./region-answer.js').FetchRegions} fetchRegions
 * @property {Pick<Location, 'href'>} location
 * @property {() => boolean} backgroundAlerts whether a hidden tab needs new questions
 * @property {(region: Element) => void} onSwap called with each region swapped in
 * @property {(region: Element, incoming: Element) => void} onLeft called with each region that its own script
 *   keeps current, and what the server says of it now
 * @property {Pick<import('./page-connection.js').PageConnection, 'stream' | 'part' | 'over'>} connection
 */

/**
 * @typedef {object} Screen
 * @property {() => void} teardown
 * @property {() => void} onNavigate drops the refreshes in flight; called when the page navigates in
 *   place
 * @property {() => void} refresh reads the regions again, for a change that no event tells of
 * @property {(isInUse: () => boolean) => void} readUnless reads them again though nothing tells of a change,
 *   and leaves the page as it is when `isInUse` says so once the answer is there; a hidden tab is read once
 *   it shows again
 * @property {(listener: StreamListener) => () => void} subscribe hands the stream to `listener`
 *   until the returned function is called
 */

/** @type {WeakSet<Element>} */
const mounted = new WeakSet();

/** @returns {Screen} */
function inert() {
  return { teardown: () => {}, onNavigate: () => {}, refresh: () => {}, readUnless: () => {}, subscribe: () => () => {} };
}

/**
 * Keeps the screen's regions current while events arrive. Mounting the same element again
 * answers a screen that does nothing.
 * @param {Element} app the `.app` element
 * @param {ScreenDeps} deps
 * @returns {Screen}
 */
export function mountScreen(app, deps) {
  if (mounted.has(app) || !(app instanceof HTMLElement)) {
    return inert();
  }
  /** @type {import('./screen-config.js').ScreenConfig} */
  let config;
  try {
    config = parseScreenConfig(app.dataset);
  } catch (error) {
    console.error('yw: the screen is missing its live configuration', error);
    return inert();
  }
  mounted.add(app);
  const { fetchRegions, location, onSwap, onLeft, connection } = deps;
  const { kinds } = config;
  const refreshing = asksItsAddress(kinds);
  const doc = app.ownerDocument;
  const controller = new AbortController();
  const { signal } = controller;
  const stream = new AbortController();
  const notices = pageNotices(doc);
  const listeners = streamListeners((error) => {
    console.error('yw: a listener of the stream failed', error);
  });
  let ended = false;
  /** The refreshes in flight: the scheduler makes one at a time, and the page's connection makes its own. @type {Set<AbortController>} */
  const inflight = new Set();
  const reads = inOrder();

  const dropReads = () => inflight.forEach((one) => one.abort());

  const showChanged = () => notices.showChanged(reloadAddress(kinds, location.href));

  const state = () => ({ ended, hidden: doc.hidden && !deps.backgroundAlerts() });

  /** @param {unknown} error */
  const onError = (error) => {
    console.error('yw: the screen could not be refreshed', error);
  };

  const refreshes = scheduleRefreshes({ windowMs: BURST_MS, timer: PAGE_TIMER, state, run: () => refresh(), onError });

  /** What leaves the page as it is when it is read once it shows again; null while no such reading is owed. @type {(() => boolean) | null} */
  let owedUnless = null;

  const end = () => {
    if (ended) {
      return;
    }
    ended = true;
    refreshes.stop();
    dropReads();
    stream.abort();
    connection.over();
    notices.showEnded();
    listeners.each((listener) => listener.onEnded?.());
  };

  const regions = regionApplier(app, {
    swap: (current, incoming) => onSwap(swapKeepingPlace(current, incoming)),
    leave: onLeft,
    onReleased: () => refreshes.request(),
    signal,
  });

  /**
   * What an answer without regions leads to.
   * @type {{ [K in Exclude<import('./region-answer.js').RegionsAnswer['kind'], 'ok'>]: () => void }}
   */
  const unanswered = {
    'signed-out': end,
    failed: () => part.read(false),
    unanswered: () => part.read(false),
  };

  /**
   * Reads the regions and applies them, unless `isInUse` says of the page then that it has to stay as it is.
   * @param {() => boolean} [isInUse]
   * @returns {Promise<void>}
   */
  const refresh = async (isInUse = () => false) => {
    const names = SCREEN_REGIONS.filter((name) => findRegion(app, name) !== null);
    if (!refreshing || names.length === 0) {
      return;
    }
    const fetchedFor = location.href;
    const turn = reads.begin();
    const mine = new AbortController();
    inflight.add(mine);
    /** @type {import('./region-answer.js').RegionsAnswer} */
    let answer;
    try {
      answer = await fetchRegions(fetchedFor, names, { signal: AbortSignal.any([signal, mine.signal]) });
    } catch (error) {
      if (mine.signal.aborted || signal.aborted || turn.isLate()) {
        return;
      }
      console.error('yw: the screen could not be refreshed', error);
      part.read(false);
      return;
    } finally {
      inflight.delete(mine);
    }
    if (ended || mine.signal.aborted || signal.aborted || turn.isLate()) {
      return;
    }
    if (!answerStillWanted(fetchedFor, location.href)) {
      refreshes.request();
      return;
    }
    if (answer.kind === 'ok') {
      if (isInUse()) {
        return;
      }
      turn.isShown();
      part.read(true);
      doc.title = answer.title;
      if (regions.apply(answer.regions, names)) {
        showChanged();
      } else {
        notices.hideChanged();
      }
      return;
    }
    unanswered[answer.kind]();
  };

  doc.addEventListener('visibilitychange', () => {
    if (doc.hidden) {
      return;
    }
    refreshes.shown();
    const isInUse = owedUnless;
    owedUnless = null;
    if (isInUse !== null && !ended) {
      refresh(isInUse).catch(onError);
    }
  }, { signal });

  const part = connection.part(() => refresh());

  follow({
    config: config.stream,
    link: connection.stream,
    backgroundAlerts: deps.backgroundAlerts,
    signal: AbortSignal.any([signal, stream.signal]),
    onEvent: (event) => {
      if (isRelevant(event, kinds)) {
        refreshes.request();
      }
      listeners.each((listener) => listener.onEvent?.(event));
    },
    onEnded: end,
    onResync: (from) => {
      if (refreshing) {
        refreshes.request();
      }
      listeners.each((listener) => listener.onResync?.(from));
    },
  });

  return {
    teardown: () => {
      controller.abort();
      part.leave();
      refreshes.stop();
      dropReads();
      listeners.clear();
      mounted.delete(app);
    },
    onNavigate: () => {
      if (inflight.size > 0) {
        dropReads();
        refreshes.request();
      }
    },
    refresh: () => refreshes.request(),
    readUnless: (isInUse) => {
      const { hidden } = state();
      if (hidden) {
        owedUnless = isInUse;
      } else if (!ended) {
        refresh(isInUse).catch(onError);
      }
    },
    subscribe: listeners.subscribe,
  };
}
