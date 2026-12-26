// @ts-check
/**
 * The page of the settings, put together: the choices the browser keeps, and the server's door, which
 * tells what the person's machines are set to. No event of the project tells of a machine, so they are
 * read again and again while the page is in sight.
 */

import { openControlFeed } from './kanban-control-feed.js';
import { kanbanGateway } from './kanban-gateway.js';
import { PAGE_TIMER } from './page-timer.js';
import { commandKeyOf } from './platform.js';
import { h, render } from './preact.js';
import { doorOf } from './screen-config.js';
import { SettingsView } from './settings-view.js';

/**
 * What the page of the settings is given.
 * @typedef {object} SettingsPageDeps
 * @property {Window} window
 * @property {import('./look.js').PageLook} look
 * @property {import('./send-key.js').SendKey} sends
 * @property {import('./browser-alerts.js').BrowserAlerts} alerts
 * @property {() => void} showHelp
 * @property {() => void} onSignedOut
 */

/**
 * Draws the settings into their element and keeps them current; answers its teardown.
 * @param {HTMLElement} root the element of the page
 * @param {SettingsPageDeps} deps
 * @returns {() => void}
 * @throws {import('./shape.js').ContractError} when the page lacks its configuration
 */
export function mountSettings(root, { window, look, sends, alerts, showHelp, onSignedOut }) {
  const { document } = window;
  const commandKey = commandKeyOf(window);
  const ports = { look, sends, alerts, showHelp };
  const gateway = kanbanGateway(doorOf(root.dataset));
  const machines = openControlFeed({
    read: gateway.control,
    timer: PAGE_TIMER,
    hidden: () => document.hidden,
    held: () => true,
    works: () => false,
    onChange: () => draw(),
    onSignedOut,
  });
  const draw = () => render(h(SettingsView, { ports, known: machines.state(), commandKey }), root);
  const read = () => {
    machines.news().catch((error) => console.error('yw: the machines could not be read', error));
  };
  const seen = () => {
    if (!document.hidden) {
      read();
    }
  };

  root.replaceChildren();
  draw();
  read();
  const leaveLook = look.subscribe(draw);
  const leaveSends = sends.subscribe(draw);
  const leaveAlerts = alerts.subscribe(draw);
  document.addEventListener('visibilitychange', seen);

  return () => {
    document.removeEventListener('visibilitychange', seen);
    leaveLook();
    leaveSends();
    leaveAlerts();
    machines.stop();
    render(null, root);
  };
}
