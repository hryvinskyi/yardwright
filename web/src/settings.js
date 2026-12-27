// @ts-check
/**
 * The page of the settings, put together: who the person is, which the page says, the choices the
 * browser keeps, and the server's door, which keeps the person's texts and tells what their machines are
 * set to. No event of the project tells of a machine, so they are read again and again while the page is
 * in sight.
 */

import { accountOf } from './account.js';
import { openControlFeed } from './kanban-control-feed.js';
import { kanbanGateway } from './kanban-gateway.js';
import { PAGE_TIMER } from './page-timer.js';
import { commandKeyOf } from './platform.js';
import { h, render } from './preact.js';
import { doorOf } from './screen-config.js';
import { SettingsView } from './settings-view.js';
import { textDesk } from './text-desk.js';

/**
 * What the page of the settings is given.
 * @typedef {object} SettingsPageDeps
 * @property {Window} window
 * @property {import('./look.js').PageLook} look
 * @property {import('./send-key.js').SendKey} sends
 * @property {import('./editors.js').EditorChoice} editors
 * @property {import('./browser-alerts.js').BrowserAlerts} alerts
 * @property {() => void} showHelp
 * @property {() => void} onSignedOut
 */

/**
 * Draws the settings into their element and keeps them current; answers its teardown.
 * @param {HTMLElement} root the element of the page
 * @param {HTMLElement} app the `.app` element, which names the server's door
 * @param {SettingsPageDeps} deps
 * @returns {() => void}
 * @throws {import('./shape.js').ContractError} when the page lacks its configuration
 */
export function mountSettings(root, app, { window, look, sends, editors, alerts, showHelp, onSignedOut }) {
  const { document } = window;
  const commandKey = commandKeyOf(window);
  const account = accountOf(root.dataset);
  const gateway = kanbanGateway(doorOf(app.dataset));
  const texts = textDesk({ savedTexts: gateway.savedTexts, send: gateway.send, onChange: () => draw(), onSignedOut });
  const ports = { look, sends, editors, alerts, texts, showHelp };
  let stands = true;
  const machines = openControlFeed({
    read: gateway.control,
    timer: PAGE_TIMER,
    hidden: () => document.hidden,
    held: () => true,
    works: () => false,
    onChange: () => draw(),
    onSignedOut,
  });
  /** An answer can come after the teardown: it draws nothing then. */
  const draw = () => {
    if (stands) {
      render(h(SettingsView, { ports, account, known: machines.state(), commandKey }), root);
    }
  };
  const read = () => {
    machines.news().catch((error) => console.error('yw: the machines could not be read', error));
    texts.read().catch((error) => console.error('yw: the saved texts could not be read', error));
  };
  const seen = () => {
    if (!document.hidden) {
      read();
    }
  };

  root.replaceChildren();
  draw();
  // The parts are drawn after the browser looked for the one its address names.
  document.getElementById(window.location.hash.slice(1))?.scrollIntoView();
  read();
  const leaveLook = look.subscribe(draw);
  const leaveSends = sends.subscribe(draw);
  const leaveEditors = editors.subscribe(draw);
  const leaveAlerts = alerts.subscribe(draw);
  document.addEventListener('visibilitychange', seen);

  return () => {
    stands = false;
    document.removeEventListener('visibilitychange', seen);
    leaveLook();
    leaveSends();
    leaveEditors();
    leaveAlerts();
    machines.stop();
    render(null, root);
  };
}
