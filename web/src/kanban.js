// @ts-check
/**
 * The board of a page, put together: the server's door, what the board shows, its views, the alerts
 * it calls its person with, and the page's event stream that says when to read it again. While the
 * person wants alerts, the board is read in a hidden tab too.
 */

import { CALLED, arrivals } from './alerts.js';
import { isRelevant } from './change-following.js';
import { refuseDrops } from './kanban-attach-view.js';
import { kanbanGateway } from './kanban-gateway.js';
import { createKanban } from './kanban-store.js';
import { KanbanView } from './kanban-view.js';
import { h, render } from './preact.js';
import { scheduleRefreshes } from './refresh-scheduler.js';
import { parseScreenConfig } from './screen-config.js';
import { ContractError } from './shape.js';
import { isLocalPath } from './view-config.js';

/** How long the events of one burst are gathered before the board is read, in milliseconds. */
const BURST_MS = 500;

/** How often the ages on the board are worded again, in milliseconds. */
const AGES_MS = 60_000;

/** @type {import('./coalesce.js').Timer<ReturnType<typeof setTimeout>>} */
const TIMER = Object.freeze({
  set: (run, ms) => setTimeout(run, ms),
  clear: (handle) => clearTimeout(handle),
});

/**
 * What the board is given by the page.
 * @typedef {object} BoardDeps
 * @property {{ now(): Date }} clock
 * @property {import('./stream-catch-up.js').SubscribeAfter} subscribe
 * @property {Window} window
 * @property {import('./browser-alerts.js').BrowserAlerts} alerts
 * @property {() => void} onSignedOut
 */

/**
 * What the board's element says about it.
 * @param {import('./view-config.js').DataAttributes} data
 * @returns {{ base: string, token: string }}
 * @throws {ContractError}
 */
function configOf({ api = '', formToken = '' }) {
  if (!isLocalPath(api)) {
    throw new ContractError('dataset.api', 'a path of this service');
  }
  if (formToken === '') {
    throw new ContractError('dataset.formToken', 'a value');
  }
  return { base: api, token: formToken };
}

/**
 * Draws the board into its element and keeps it current; answers its teardown.
 * @param {HTMLElement} root the element of the board
 * @param {HTMLElement} app the `.app` element, which says what the screen follows and from where
 * @param {BoardDeps} deps
 * @returns {() => void}
 * @throws {ContractError} when the page lacks the board's configuration
 */
export function mountKanban(root, app, { clock, subscribe, window, alerts, onSignedOut }) {
  const { base, token } = configOf(root.dataset);
  const { stream, kinds } = parseScreenConfig(app.dataset);
  const { document, history, location, navigator } = window;
  const kanban = createKanban({
    gateway: kanbanGateway({ base, token }),
    address: {
      href: () => location.href,
      push: (path) => history.pushState(null, '', path),
      replace: (path) => history.replaceState(null, '', path),
    },
    timer: TIMER,
    hidden: () => document.hidden,
    newKey: () => Array.from(window.crypto.getRandomValues(new Uint8Array(16)), (byte) => byte.toString(16).padStart(2, '0')).join(''),
    now: () => clock.now(),
    onSignedOut,
  });
  /** @type {import('./kanban-view.js').PagePorts} */
  const page = {
    copy: (text) => navigator.clipboard.writeText(text),
    follow: ({ href, outside }) => {
      if (outside) {
        window.open(href, '_blank', 'noopener,noreferrer');
      } else {
        location.assign(href);
      }
    },
    origin: location.origin,
    now: () => clock.now(),
    alerts,
  };
  const controller = new AbortController();
  const { signal } = controller;
  const onError = (/** @type {unknown} */ error) => {
    if (!signal.aborted) {
      console.error('yw: the board could not be brought up to date', error);
    }
  };
  const draw = () => render(h(KanbanView, { kanban, state: kanban.state(), root, page, now: clock.now() }), root);
  const refreshes = scheduleRefreshes({
    windowMs: BURST_MS,
    timer: TIMER,
    state: () => ({ ended: kanban.state().stream === 'ended', hidden: document.hidden && !alerts.active() }),
    run: kanban.refresh,
    onError,
  });

  let { board: seen } = kanban.state();
  const call = () => {
    const { board } = kanban.state();
    if (board !== null && board !== seen) {
      const why = arrivals(seen, board);
      seen = board;
      alerts.show(why.map((reason) => CALLED[reason]));
    }
  };
  let { note: told } = alerts.state();
  const onAlerts = () => {
    const { note } = alerts.state();
    if (note !== told && note !== '') {
      kanban.say(note);
    }
    told = note;
    draw();
  };

  root.replaceChildren();
  kanban.subscribe(draw);
  kanban.subscribe(call);
  const leaveAlerts = alerts.subscribe(onAlerts);
  draw();
  kanban.refresh().catch(onError);
  const unsubscribe = subscribe({
    onEvent: (event) => {
      if (isRelevant(event, kinds)) {
        refreshes.request();
      }
    },
    onState: kanban.follow,
    onResync: refreshes.request,
  }, stream.after);
  window.addEventListener('popstate', () => {
    kanban.showAddress().catch(onError);
  }, { signal });
  refuseDrops(document, signal);
  document.addEventListener('visibilitychange', () => {
    if (!document.hidden) {
      refreshes.shown();
      kanban.seenAgain();
    }
  }, { signal });
  const ages = setInterval(draw, AGES_MS);

  return () => {
    controller.abort();
    clearInterval(ages);
    leaveAlerts();
    unsubscribe();
    refreshes.stop();
    kanban.stop();
    render(null, root);
  };
}
