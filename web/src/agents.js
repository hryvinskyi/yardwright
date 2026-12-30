// @ts-check
/**
 * The page of the agents, put together: the server's door, what the office and the list of the runs
 * show, their view, and the page's event stream that says when to read them again. What is not in sight
 * is not read.
 */

import { AgentsPage } from './agents-page.js';
import { createAgents } from './agents-store.js';
import { isRelevant } from './change-following.js';
import { connected } from './connection-view.js';
import { kanbanGateway } from './kanban-gateway.js';
import { PAGE_TIMER } from './page-timer.js';
import { h, render } from './preact.js';
import { scheduleRefreshes } from './refresh-scheduler.js';
import { createRuns } from './runs-store.js';
import { parseScreenConfig } from './screen-config.js';

/** How long the events of one burst are gathered before the board is read, in milliseconds. */
const BURST_MS = 500;

/** How often the ages on the page are worded again, in milliseconds. */
const AGES_MS = 60_000;

/**
 * What the page of the agents is given.
 * @typedef {object} AgentsPageDeps
 * @property {{ now(): Date }} clock
 * @property {import('./stream-catch-up.js').SubscribeAfter} subscribe
 * @property {import('./page-connection.js').PageConnection} connection
 * @property {import('./server-door.js').DoorOptions} door
 * @property {Window} window
 * @property {Pick<import('./look.js').PageLook, 'isDark' | 'subscribe'>} look
 * @property {() => void} onSignedOut
 */

/**
 * Draws the agents into their element and keeps them current; answers its teardown.
 * @param {HTMLElement} root the element of the page
 * @param {HTMLElement} app the `.app` element, which says what the screen follows
 * @param {AgentsPageDeps} deps
 * @returns {() => void}
 * @throws {import('./shape.js').ContractError} when the page lacks its configuration
 */
export function mountAgents(root, app, { clock, subscribe, connection, door, window, look, onSignedOut }) {
  const { stream, kinds } = parseScreenConfig(app.dataset);
  const { document, history, location } = window;
  const calm = window.matchMedia('(prefers-reduced-motion: reduce)');
  const gateway = kanbanGateway(door);
  const controller = new AbortController();
  const { signal } = controller;
  const onError = (/** @type {unknown} */ error) => {
    if (!signal.aborted) {
      console.error('yw: the agents could not be brought up to date', error);
    }
  };
  let isOver = false;
  /** The session is over for both once either finds it so. */
  const signedOut = () => {
    if (!isOver) {
      isOver = true;
      agents.end();
      runs.end();
      onSignedOut();
    }
  };
  const runs = createRuns({
    gateway,
    address: {
      href: () => location.href,
      push: (path) => history.pushState(null, '', path),
      replace: (path) => history.replaceState(null, '', path),
    },
    timer: PAGE_TIMER,
    hidden: () => document.hidden,
    onRead: (isRead) => part.read(isRead),
    onSignedOut: signedOut,
    onError,
  });
  const isOffice = () => runs.state().place.view === 'office';
  const agents = createAgents({
    gateway,
    timer: PAGE_TIMER,
    hidden: () => document.hidden || !isOffice(),
    onRead: (isRead) => {
      if (isOffice()) {
        part.read(isRead);
      }
    },
    onSignedOut: signedOut,
  });
  const refresh = async () => {
    await Promise.all([runs.refresh(), isOffice() ? agents.refresh() : null]);
  };
  const part = connection.part(refresh);
  /** Reads what the page turned to, and goes on with the steps of the office. */
  const turned = () => {
    refresh().catch(onError);
    agents.seenAgain();
  };
  const draw = () => render(connected(connection, h(AgentsPage, {
    agents,
    runs,
    turnTo: (view) => {
      runs.turnTo(view);
      turned();
    },
    follow: (path) => location.assign(path),
    sight: { calm: calm.matches, dark: look.isDark() },
    now: clock.now(),
  })), root);
  const refreshes = scheduleRefreshes({
    windowMs: BURST_MS,
    timer: PAGE_TIMER,
    state: () => ({ ended: agents.state().isOver, hidden: document.hidden }),
    run: refresh,
    onError,
  });

  root.replaceChildren();
  agents.subscribe(draw);
  runs.subscribe(draw);
  draw();
  refresh().catch(onError);
  const unsubscribe = subscribe({
    onEvent: (event) => {
      if (isRelevant(event, kinds)) {
        refreshes.request();
      }
    },
    onEnded: signedOut,
    onResync: refreshes.request,
  }, stream.after);
  document.addEventListener('visibilitychange', () => {
    if (!document.hidden) {
      refreshes.shown();
      agents.seenAgain();
      runs.refresh();
    }
  }, { signal });
  window.addEventListener('popstate', () => {
    runs.showAddress();
    turned();
  }, { signal });
  calm.addEventListener('change', draw, { signal });
  const leaveLook = look.subscribe(draw);
  const leaveConnection = connection.subscribe(draw);
  const ages = setInterval(draw, AGES_MS);

  return () => {
    controller.abort();
    clearInterval(ages);
    leaveLook();
    leaveConnection();
    part.leave();
    unsubscribe();
    refreshes.stop();
    agents.stop();
    runs.stop();
    render(null, root);
  };
}
