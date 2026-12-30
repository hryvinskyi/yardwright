// @ts-check
/**
 * The card on Now that leads a new member to their first run, put together. It starts from what the page
 * holds of the steps they took. No event of the project tells of a machine, so while the card is in sight
 * the steps are read again and again. It stands outside the regions that the page replaces, and goes once
 * the last step is taken or the person hides it.
 */

import { firstStepsCard } from './first-steps-kept.js';
import { browserRows, goesOn, parseWay, serverRows } from './first-steps-rows.js';
import { FirstStepsView } from './first-steps-view.js';
import { isFocusLost } from './focus-lost.js';
import { PAGE_TIMER } from './page-timer.js';
import { h, render } from './preact.js';
import { openDoor } from './server-door.js';
import { required } from './view-config.js';

/** How long after a read the next is made, in milliseconds. */
const EVERY_MS = 15_000;

/**
 * What the card is given.
 * @typedef {object} FirstStepsDeps
 * @property {Window} window
 * @property {import('./page-connection.js').PageConnection} connection
 * @property {import('./server-door.js').DoorOptions} door
 * @property {Pick<import('./editors.js').EditorChoice, 'chosen' | 'subscribe'>} editors
 * @property {Pick<import('./browser-alerts.js').BrowserAlerts, 'state' | 'subscribe'>} alerts
 * @property {() => void} onSignedOut
 */

/**
 * Draws the card into its element and keeps it current; answers its teardown.
 * @param {HTMLElement} root the element of the card
 * @param {FirstStepsDeps} deps
 * @returns {() => void}
 * @throws {import('./shape.js').ContractError} when the page lacks what the card starts from
 */
export function mountFirstSteps(root, { window, connection, door, editors, alerts, onSignedOut }) {
  const { document, navigator } = window;
  const { read } = openDoor(door);
  const card = firstStepsCard(window);
  const install = required(root.dataset, 'install');
  const stopped = new AbortController();
  const { signal } = stopped;
  let way = parseWay(JSON.parse(required(root.dataset, 'firstSteps')));
  /** Whether it was hidden on this page: a browser that keeps nothing keeps no choice either. */
  let isHidden = false;
  let isReading = false;
  /** @type {{ handle: ReturnType<typeof setTimeout> } | null} */
  let next = null;

  const isShown = () => !signal.aborted && !isHidden && card.chosen() === 'shown' && goesOn(way);

  const draw = () => {
    const hadFocus = root.contains(document.activeElement);
    const { alerts: stand, sound } = alerts.state();
    render(isShown()
      ? h(FirstStepsView, {
        steps: serverRows(way, install),
        choices: browserRows({ hasEditor: editors.chosen() !== 'none', isCalled: stand === 'on' && sound }),
        copies: navigator.clipboard !== undefined,
        onHide: () => {
          card.choose('hidden');
          isHidden = true;
          draw();
        },
      })
      : null, root);
    if (hadFocus && isFocusLost()) {
      const heading = root.querySelector('h2') ?? document.querySelector('[data-region="list"] h1');
      if (heading instanceof HTMLElement) {
        heading.focus();
      }
    }
  };

  /** Reads the steps once. A read that failed changes nothing: the next one is soon made. */
  const readOnce = async () => {
    const answer = await read('/first-steps', parseWay, signal);
    if (signal.aborted) {
      return;
    }
    if (answer.kind === 'signed-out') {
      stop();
      onSignedOut();
    } else if (answer.kind === 'ok') {
      way = answer.value;
      draw();
    }
  };

  /** A read that was given up says nothing; any other fault is the page's own. @param {unknown} error */
  const onStopped = (error) => {
    if (!signal.aborted) {
      throw error;
    }
  };

  /** Reads now and then again and again, while somebody can see what comes of it. */
  const look = async () => {
    if (next !== null) {
      PAGE_TIMER.clear(next.handle);
      next = null;
    }
    if (isReading || document.hidden || !isShown()) {
      return;
    }
    isReading = true;
    await readOnce().catch(onStopped);
    isReading = false;
    later();
  };
  const later = () => {
    if (isShown()) {
      next = { handle: PAGE_TIMER.set(lookOnce, EVERY_MS) };
    }
  };
  const lookOnce = () => {
    look().catch((error) => console.error('yw: the first steps could not be read', error));
  };
  const chosen = () => {
    isHidden = false;
    draw();
    lookOnce();
  };

  draw();
  later();
  const part = connection.part(look);
  const leaveCard = card.subscribe(chosen);
  const leaveEditors = editors.subscribe(draw);
  const leaveAlerts = alerts.subscribe(draw);
  document.addEventListener('visibilitychange', lookOnce);

  const stop = () => {
    stopped.abort();
    if (next !== null) {
      PAGE_TIMER.clear(next.handle);
    }
    document.removeEventListener('visibilitychange', lookOnce);
    part.leave();
    leaveCard();
    leaveEditors();
    leaveAlerts();
  };

  return () => {
    stop();
    render(null, root);
  };
}
