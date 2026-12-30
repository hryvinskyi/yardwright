// @ts-check
/**
 * The page of the project, put together: the server's door, and the stream that tells when somebody
 * changes the project, who is in it or what they may do. The changes of one burst are read once.
 */

import { isRelevant } from './change-following.js';
import { PAGE_TIMER } from './page-timer.js';
import { h, render } from './preact.js';
import { projectDesk } from './project-desk.js';
import { projectGateway } from './project-gateway.js';
import { ProjectView } from './project-view.js';
import { scheduleRefreshes } from './refresh-scheduler.js';
import { doorOf, parseScreenConfig } from './screen-config.js';
import { openDoor } from './server-door.js';
import { required } from './view-config.js';

/**
 * What the page of the project is given.
 * @typedef {object} ProjectPageDeps
 * @property {Window} window
 * @property {import('./stream-catch-up.js').SubscribeAfter} subscribe
 * @property {() => void} onSignedOut
 */

/** The changes the page shows. */
const SHOWN_CHANGES = new Set(['project_changed', 'member_joined', 'member_role_changed', 'member_removed', 'project_ending', 'project_kept']);

/** How long the changes of one burst are gathered, in milliseconds. */
const BURST_MS = 500;

/**
 * Copies a text, and answers whether it was copied; `null` where a page may not, as without HTTPS.
 * @param {Clipboard | undefined} clipboard
 * @returns {import('./project-view.js').ProjectPorts['copy']}
 */
const copyingWith = (clipboard) => (clipboard === undefined
  ? null
  : (text) => clipboard.writeText(text).then(() => true, () => false));

/**
 * Draws the project into its element and keeps it current; answers its teardown.
 * @param {HTMLElement} root the element of the page
 * @param {HTMLElement} app the `.app` element, which names the server's door and the stream
 * @param {ProjectPageDeps} deps
 * @returns {() => void}
 * @throws {import('./shape.js').ContractError} when the page lacks its configuration
 */
export function mountProject(root, app, { window, subscribe, onSignedOut }) {
  const { document } = window;
  const door = doorOf(app.dataset);
  let stands = true;
  const desk = projectDesk({ gateway: projectGateway(openDoor(door)), onChange: () => draw(), onSignedOut });
  const ports = { desk, me: required(root.dataset, 'handle'), base: door.base, copy: copyingWith(window.navigator.clipboard) };
  /** An answer can come after the teardown: it draws nothing then. */
  const draw = () => {
    if (stands) {
      render(h(ProjectView, { ports }), root);
    }
  };
  const unread = (/** @type {unknown} */ error) => console.error('yw: the project could not be read', error);
  const changes = scheduleRefreshes({
    windowMs: BURST_MS,
    timer: PAGE_TIMER,
    state: () => ({ ended: false, hidden: document.hidden }),
    run: desk.read,
    onError: unread,
  });
  const seen = () => {
    if (!document.hidden) {
      desk.read().catch(unread);
    }
  };

  root.replaceChildren();
  draw();
  desk.read().catch(unread);
  const leaveStream = subscribe({
    onEvent: (event) => {
      if (isRelevant(event, SHOWN_CHANGES)) {
        changes.request();
      }
    },
    onResync: changes.request,
  }, parseScreenConfig(app.dataset).stream.after);
  document.addEventListener('visibilitychange', seen);

  return () => {
    stands = false;
    document.removeEventListener('visibilitychange', seen);
    leaveStream();
    changes.stop();
    render(null, root);
  };
}
