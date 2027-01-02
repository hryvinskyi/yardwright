// @ts-check
/**
 * The page of the settings, put together: who the person is, which the page says, the choices the
 * browser keeps, and the server's door, which keeps the person's texts and the project's labels and
 * tells what the person's machines are set to. The labels are read again when somebody changes one, or an
 * item, as the page says how many items have each: once for the changes of one burst. No event of the
 * project tells of a machine, so the machines are read again and again while the page is in sight.
 */

import { accountOf } from './account.js';
import { isRelevant } from './change-following.js';
import { connected } from './connection-view.js';
import { firstStepsCard } from './first-steps-kept.js';
import { openControlFeed } from './kanban-control-feed.js';
import { kanbanGateway } from './kanban-gateway.js';
import { browserKept } from './kept-all.js';
import { labelDesk } from './label-desk.js';
import { checkDesk } from './machine-check-desk.js';
import { machineCodes } from './machine-codes.js';
import { commandsDesk } from './machine-commands-desk.js';
import { endDesk } from './machine-end-desk.js';
import { pipelinesDesk } from './machine-pipelines-desk.js';
import { machinePlaces } from './machine-places.js';
import { poolDesk } from './machine-pool-desk.js';
import { projectDesk } from './machine-project-desk.js';
import { sealing } from './machine-seal.js';
import { setupDesk } from './machine-setup-desk.js';
import { toolsDesk } from './machine-tools-desk.js';
import { mailDesk } from './mail-desk.js';
import { showNamedPart } from './named-part.js';
import { newKeyOf } from './new-key.js';
import { PAGE_TIMER } from './page-timer.js';
import { commandKeyOf } from './platform.js';
import { h, render } from './preact.js';
import { problemReport } from './problem-report.js';
import { scheduleRefreshes } from './refresh-scheduler.js';
import { parseScreenConfig } from './screen-config.js';
import { SettingsView } from './settings-view.js';
import { textDesk } from './text-desk.js';

/**
 * What the page of the settings is given.
 * @typedef {object} SettingsPageDeps
 * @property {Window & typeof globalThis} window
 * @property {import('./stream-catch-up.js').SubscribeAfter} subscribe
 * @property {import('./page-connection.js').PageConnection} connection
 * @property {import('./server-door.js').DoorOptions} door
 * @property {import('./look.js').PageLook} look
 * @property {import('./page-language.js').PageLanguage} language
 * @property {import('./send-key.js').SendKey} sends
 * @property {import('./editors.js').EditorChoice} editors
 * @property {import('./browser-alerts.js').BrowserAlerts} alerts
 * @property {import('./release-news.js').ReleaseNews} releases
 * @property {() => void} showHelp
 * @property {() => void} onSignedOut
 */

/** The changes of the project that the page shows: of its labels, and of the items that have them. */
const SHOWN_CHANGES = new Set(['label_changed', 'item_changed', 'item_created']);

/**
 * What seals the asks about what a machine executes; `null` where the browser gives a page no such thing, as without HTTPS.
 * @param {Window} window
 */
const sealingOf = ({ isSecureContext, crypto }) => (isSecureContext
  ? sealing({ subtle: crypto.subtle, random: (bytes) => crypto.getRandomValues(bytes) })
  : null);

/** How long the changes of one burst are gathered, in milliseconds. */
const BURST_MS = 500;

/**
 * Draws the settings into their element and keeps them current; answers its teardown.
 * @param {HTMLElement} root the element of the page
 * @param {HTMLElement} app the `.app` element, which names the stream
 * @param {SettingsPageDeps} deps
 * @returns {() => void}
 * @throws {import('./shape.js').ContractError} when the page lacks its configuration
 */
export function mountSettings(root, app, { window, subscribe, connection, door, look, language, sends, editors, alerts, releases, showHelp, onSignedOut }) {
  const { document } = window;
  const commandKey = commandKeyOf(window);
  const account = accountOf(root.dataset);
  const gateway = kanbanGateway(door);
  const asking = { send: gateway.send, onChange: () => draw(), onSignedOut };
  const texts = textDesk({ ask: gateway.savedTexts, ...asking });
  const labels = labelDesk({ ask: gateway.labels, ...asking });
  const mail = root.dataset.offersMail === undefined ? null : mailDesk({ ask: gateway.mail, ...asking });
  let stands = true;
  const machines = openControlFeed({
    read: gateway.control,
    timer: PAGE_TIMER,
    hidden: () => document.hidden,
    held: () => true,
    works: () => false,
    onChange: () => {
      ends.heard();
      draw();
    },
    onSignedOut,
  });
  const readMachines = () => machines.news().catch((error) => {
    console.error('yw: the machines could not be read', error);
    return false;
  });
  const ofMachines = { timer: PAGE_TIMER, newKey: newKeyOf(window), onSaved: readMachines, ...asking };
  const setups = setupDesk({ setup: gateway.setup, ...ofMachines });
  const ofSealed = { sealed: gateway.sealed, sealing: sealingOf(window), codes: machineCodes(), ...ofMachines };
  const commands = commandsDesk(ofSealed);
  const pipelines = pipelinesDesk(ofSealed);
  const pools = poolDesk({ ...ofSealed, hidden: () => document.hidden });
  const tools = toolsDesk(ofSealed);
  const projects = projectDesk(ofSealed);
  const checks = checkDesk(ofSealed);
  const ends = endDesk({ gateway, known: machines.state, look: readMachines, newer: machines.newer, timer: PAGE_TIMER, onChange: () => draw(), onSignedOut });
  const firstSteps = firstStepsCard(window);
  const kept = browserKept(window, { look, language, alerts });
  const places = machinePlaces(window);
  const ofReport = { release: releases.release, browser: window.navigator.userAgent, support: root.dataset.support };
  const ports = { look, language, firstSteps, sends, editors, places, alerts, kept, mail, texts, labels, setups, commands, pipelines, pools, tools, projects, checks, ends, releases, showHelp };
  /** An answer can come after the teardown: it draws nothing then. */
  const draw = () => {
    if (stands) {
      const known = machines.state();
      const report = problemReport({ ...ofReport, versions: known.machines.flatMap(({ version }) => version ?? []) });
      render(connected(connection, h(SettingsView, { ports: { ...ports, report }, account, known, commandKey })), root);
    }
  };
  const labelsUnread = (/** @type {unknown} */ error) => console.error('yw: the labels could not be read', error);
  const changes = scheduleRefreshes({
    windowMs: BURST_MS,
    timer: PAGE_TIMER,
    state: () => ({ ended: false, hidden: document.hidden }),
    run: labels.read,
    onError: labelsUnread,
  });
  const read = () => {
    pools.wake();
    return Promise.all([
      labels.read().catch(labelsUnread),
      readMachines(),
      texts.read().catch((error) => console.error('yw: the saved texts could not be read', error)),
      mail?.read().catch((error) => console.error('yw: the mail address could not be read', error)),
    ]);
  };
  const seen = () => {
    if (!document.hidden) {
      read();
    }
  };

  root.replaceChildren();
  draw();
  showNamedPart(window, read());
  const leaveStream = subscribe({
    onEvent: (event) => {
      if (isRelevant(event, SHOWN_CHANGES)) {
        changes.request();
      }
    },
    onResync: changes.request,
  }, parseScreenConfig(app.dataset).stream.after);
  const part = connection.part(read);
  const leaveConnection = connection.subscribe(draw);
  const leaveLook = look.subscribe(draw);
  const leaveLanguage = language.subscribe(draw);
  const leaveFirstSteps = firstSteps.subscribe(draw);
  const leaveReleases = releases.subscribe(draw);
  const leaveSends = sends.subscribe(draw);
  const leaveEditors = editors.subscribe(draw);
  const leavePlaces = places.subscribe(draw);
  const leaveAlerts = alerts.subscribe(draw);
  document.addEventListener('visibilitychange', seen);

  return () => {
    stands = false;
    document.removeEventListener('visibilitychange', seen);
    leaveStream();
    changes.stop();
    part.leave();
    leaveConnection();
    leaveLook();
    leaveLanguage();
    leaveFirstSteps();
    leaveReleases();
    leaveSends();
    leaveEditors();
    leavePlaces();
    leaveAlerts();
    machines.stop();
    setups.stop();
    commands.stop();
    pipelines.stop();
    pools.stop();
    tools.stop();
    projects.stop();
    checks.stop();
    ends.stop();
    render(null, root);
  };
}
