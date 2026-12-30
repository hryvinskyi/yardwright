// @ts-check
/**
 * The page of the project, put together: the server's door, and the stream that tells when somebody
 * changes the project, who is in it or what they may do. The changes of one burst are read once.
 */

import { isRelevant } from './change-following.js';
import { connected } from './connection-view.js';
import { linkOf } from './join-link.js';
import { newKeyOf } from './new-key.js';
import { newProjectDesk } from './new-project-desk.js';
import { PAGE_TIMER } from './page-timer.js';
import { h, render } from './preact.js';
import { projectDesk } from './project-desk.js';
import { projectGateway } from './project-gateway.js';
import { ProjectView } from './project-view.js';
import { scheduleRefreshes } from './refresh-scheduler.js';
import { parseScreenConfig } from './screen-config.js';
import { copyingWith } from './secret-text.js';
import { openDoor } from './server-door.js';
import { forgetPerson, keepsWordsOf } from './sign-out.js';
import { required } from './view-config.js';

/**
 * What the page of the project is given.
 * @typedef {object} ProjectPageDeps
 * @property {Window} window
 * @property {import('./stream-catch-up.js').SubscribeAfter} subscribe
 * @property {import('./page-connection.js').PageConnection} connection
 * @property {import('./server-door.js').DoorOptions} door
 * @property {() => void} onSignedOut
 */

/** The changes the page shows. */
const SHOWN_CHANGES = new Set([
  'project_changed', 'member_joined', 'member_role_changed', 'member_removed', 'invitation_made', 'invitation_withdrawn',
  'project_ending', 'project_kept',
]);

/** How long the changes of one burst are gathered, in milliseconds. */
const BURST_MS = 500;

/**
 * Draws the project into its element and keeps it current; answers its teardown.
 * @param {HTMLElement} root the element of the page
 * @param {HTMLElement} app the `.app` element, which names the stream
 * @param {ProjectPageDeps} deps
 * @returns {() => void}
 * @throws {import('./shape.js').ContractError} when the page lacks its configuration
 */
export function mountProject(root, app, { window, subscribe, connection, door, onSignedOut }) {
  const { document } = window;
  const newKey = newKeyOf(window);
  const tab = () => window.sessionStorage;
  let stands = true;
  const gateway = projectGateway(openDoor(door));
  const desk = projectDesk({ gateway, onChange: () => draw(), onSignedOut });
  const ports = {
    desk,
    projects: newProjectDesk({ send: gateway.send, onSignedOut }),
    me: required(root.dataset, 'handle'),
    base: door.base,
    copy: copyingWith(window.navigator.clipboard),
    linkWith: (/** @type {string} */ secret) => linkOf(window.location.origin, secret),
    newKey: () => `yw_${newKey()}`,
    leaving: {
      losesWords: () => keepsWordsOf(tab, door.member),
      toBoard: () => {
        forgetPerson(tab, door.member);
        window.location.assign('/ui/kanban');
      },
    },
  };
  /** An answer can come after the teardown: it draws nothing then. */
  const draw = () => {
    if (stands) {
      render(connected(connection, h(ProjectView, { ports })), root);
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
  const part = connection.part(desk.read);
  const leaveConnection = connection.subscribe(draw);
  document.addEventListener('visibilitychange', seen);

  return () => {
    stands = false;
    document.removeEventListener('visibilitychange', seen);
    leaveStream();
    part.leave();
    leaveConnection();
    changes.stop();
    render(null, root);
  };
}
