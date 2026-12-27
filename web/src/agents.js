// @ts-check
/**
 * The page of the agents, put together: the server's door, what the page shows, its view, and the
 * page's event stream that says when to read the board again.
 */

import { createAgents } from './agents-store.js';
import { AgentsView } from './agents-view.js';
import { isRelevant } from './change-following.js';
import { kanbanGateway } from './kanban-gateway.js';
import { PAGE_TIMER } from './page-timer.js';
import { h, render } from './preact.js';
import { scheduleRefreshes } from './refresh-scheduler.js';
import { doorOf, parseScreenConfig } from './screen-config.js';

/** How long the events of one burst are gathered before the board is read, in milliseconds. */
const BURST_MS = 500;

/** How often the ages on the page are worded again, in milliseconds. */
const AGES_MS = 60_000;

/**
 * What the page of the agents is given.
 * @typedef {object} AgentsPageDeps
 * @property {{ now(): Date }} clock
 * @property {import('./stream-catch-up.js').SubscribeAfter} subscribe
 * @property {Window} window
 * @property {Pick<import('./look.js').PageLook, 'isDark' | 'subscribe'>} look
 * @property {() => void} onSignedOut
 */

/**
 * Draws the agents into their element and keeps them current; answers its teardown.
 * @param {HTMLElement} root the element of the page
 * @param {HTMLElement} app the `.app` element, which says what the screen follows and through what door
 * @param {AgentsPageDeps} deps
 * @returns {() => void}
 * @throws {import('./shape.js').ContractError} when the page lacks its configuration
 */
export function mountAgents(root, app, { clock, subscribe, window, look, onSignedOut }) {
  const { stream, kinds } = parseScreenConfig(app.dataset);
  const { document } = window;
  const calm = window.matchMedia('(prefers-reduced-motion: reduce)');
  const agents = createAgents({
    gateway: kanbanGateway(doorOf(app.dataset)),
    timer: PAGE_TIMER,
    hidden: () => document.hidden,
    now: () => clock.now(),
    onSignedOut,
  });
  const controller = new AbortController();
  const { signal } = controller;
  const onError = (/** @type {unknown} */ error) => {
    if (!signal.aborted) {
      console.error('yw: the agents could not be brought up to date', error);
    }
  };
  const draw = () => render(h(AgentsView, {
    agents, state: agents.state(), sight: { calm: calm.matches, dark: look.isDark() }, now: clock.now(),
  }), root);
  const refreshes = scheduleRefreshes({
    windowMs: BURST_MS,
    timer: PAGE_TIMER,
    state: () => ({ ended: agents.state().stream === 'ended', hidden: document.hidden }),
    run: agents.refresh,
    onError,
  });

  root.replaceChildren();
  agents.subscribe(draw);
  draw();
  agents.refresh().catch(onError);
  const unsubscribe = subscribe({
    onEvent: (event) => {
      if (isRelevant(event, kinds)) {
        refreshes.request();
      }
    },
    onState: agents.follow,
    onResync: refreshes.request,
  }, stream.after);
  document.addEventListener('visibilitychange', () => {
    if (!document.hidden) {
      refreshes.shown();
      agents.seenAgain();
    }
  }, { signal });
  calm.addEventListener('change', draw, { signal });
  const leaveLook = look.subscribe(draw);
  const ages = setInterval(draw, AGES_MS);

  return () => {
    controller.abort();
    clearInterval(ages);
    leaveLook();
    unsubscribe();
    refreshes.stop();
    agents.stop();
    render(null, root);
  };
}
