// @ts-check
/**
 * The board of a page, put together: the server's door, what the board shows, its views, the alerts
 * it calls its person with, and the page's event stream that says when to read it again. While the
 * person wants alerts, the board is read in a hidden tab too.
 */

import { CALLED, arrivals } from './alerts.js';
import { isRelevant } from './change-following.js';
import { connected } from './connection-view.js';
import { filesWay } from './files-way.js';
import { refuseDrops } from './kanban-attach-view.js';
import { openFirstForm } from './kanban-first-form.js';
import { kanbanGateway } from './kanban-gateway.js';
import { hiddenColumns } from './kanban-hidden-columns.js';
import { hiddenParts } from './kanban-hidden-parts.js';
import { createKanban } from './kanban-store.js';
import { KanbanView } from './kanban-view.js';
import { newKeyOf } from './new-key.js';
import { PAGE_TIMER } from './page-timer.js';
import { commandKeyOf } from './platform.js';
import { h, render } from './preact.js';
import { scheduleRefreshes } from './refresh-scheduler.js';
import { parseScreenConfig } from './screen-config.js';
import { ofPerson } from './tab-keep.js';

/** How long the events of one burst are gathered before the board is read, in milliseconds. */
const BURST_MS = 500;

/** How often the ages on the board are worded again, in milliseconds. */
const AGES_MS = 60_000;

/**
 * What the board is given by the page.
 * @typedef {object} BoardDeps
 * @property {{ now(): Date }} clock
 * @property {import('./stream-catch-up.js').SubscribeAfter} subscribe
 * @property {import('./page-connection.js').PageConnection} connection
 * @property {import('./server-door.js').DoorOptions} door
 * @property {Window} window
 * @property {import('./browser-alerts.js').BrowserAlerts} alerts
 * @property {Pick<import('./editors.js').EditorChoice, 'editor' | 'subscribe'>} editors
 * @property {Pick<import('./machine-places.js').MachinePlaces, 'at' | 'subscribe'>} places
 * @property {import('./offers.js').Offers<import('./key-help-view.js').KeyGroup>} keyHelp
 * @property {import('./offers.js').Offers<import('./palette-commands.js').Command>} commands
 * @property {import('./command-offer.js').FieldCommands['offer']} offerActions
 * @property {() => void} onSignedOut
 */

/**
 * Draws the board into its element and keeps it current; answers its teardown.
 * @param {HTMLElement} root the element of the board
 * @param {HTMLElement} app the `.app` element, which says what the screen follows
 * @param {BoardDeps} deps
 * @returns {() => void}
 * @throws {import('./shape.js').ContractError} when the page lacks the board's configuration
 */
export function mountKanban(root, app, { clock, subscribe, connection, door, window, alerts, editors, places, keyHelp, commands, offerActions, onSignedOut }) {
  const { stream, kinds } = parseScreenConfig(app.dataset);
  const { document, history, location, navigator } = window;
  const columns = hiddenColumns(window);
  const parts = hiddenParts(window);
  const wayTo = filesWay(editors, places);
  /** @type {import('./kanban-place.js').Address} */
  const address = {
    href: () => location.href,
    push: (path) => history.pushState(null, '', path),
    replace: (path) => history.replaceState(null, '', path),
  };
  const kanban = createKanban({
    gateway: kanbanGateway(door),
    address,
    timer: PAGE_TIMER,
    hidden: () => document.hidden,
    opensFiles: (machine) => wayTo(machine).editor !== null,
    hiddenColumns: columns.hidden,
    hiddenParts: parts.hidden,
    newKey: newKeyOf(window),
    storage: () => ofPerson(window.sessionStorage, door.member),
    now: () => clock.now(),
    onRead: (isRead) => part.read(isRead),
    onSignedOut,
  });
  /** @type {import('./kanban-on-page.js').PagePorts} */
  const page = {
    // A page that was not opened over a secure connection has no clipboard, which is a refusal like any other.
    copy: async (text) => navigator.clipboard.writeText(text),
    follow: ({ href, outside }) => {
      if (outside) {
        window.open(href, '_blank', 'noopener,noreferrer');
      } else {
        location.assign(href);
      }
    },
    origin: location.origin,
    wayTo,
    now: () => clock.now(),
    alerts,
    hideColumns: columns.hide,
    hideParts: parts.hide,
    commandKey: commandKeyOf(window),
    keyHelp,
    commands,
    offerActions,
  };
  const controller = new AbortController();
  const { signal } = controller;
  const onError = (/** @type {unknown} */ error) => {
    if (!signal.aborted) {
      console.error('yw: the board could not be brought up to date', error);
    }
  };
  const part = connection.part(kanban.refresh);
  const draw = () => render(connected(connection, h(KanbanView, { kanban, state: kanban.state(), root, page, now: clock.now() })), root);
  const refreshes = scheduleRefreshes({
    windowMs: BURST_MS,
    timer: PAGE_TIMER,
    state: () => ({ ended: kanban.state().isOver, hidden: document.hidden && !alerts.active() }),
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
  const leaveWays = [editors, places].map(({ subscribe }) => subscribe(() => {
    kanban.editorChosen();
    draw();
  }));
  const leaveHiding = [columns, parts].map(({ subscribe }) => subscribe(kanban.hidingChosen));
  const leaveConnection = connection.subscribe(draw);
  draw();
  openFirstForm(kanban, address);
  kanban.refresh().catch(onError);
  const unsubscribe = subscribe({
    onEvent: (event) => {
      if (isRelevant(event, kinds)) {
        refreshes.request();
      }
    },
    onEnded: kanban.end,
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
    leaveWays.forEach((leave) => leave());
    leaveHiding.forEach((leave) => leave());
    leaveConnection();
    part.leave();
    unsubscribe();
    refreshes.stop();
    kanban.stop();
    render(null, root);
  };
}
