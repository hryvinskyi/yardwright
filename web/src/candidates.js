// @ts-check
/**
 * The candidates of a person's machines on the page of candidates, put together. They stand outside the regions
 * that the page replaces: what the person is at stays while the list of proposals is read anew, and that list says
 * which of the candidates stand there already.
 */

import { candidateDesk } from './candidate-desk.js';
import { CandidateDeskView } from './candidate-view.js';
import { connected } from './connection-view.js';
import { isFocusLost } from './focus-lost.js';
import { kanbanGateway } from './kanban-gateway.js';
import { keptText } from './kept-choice.js';
import { newKeyOf } from './new-key.js';
import { PAGE_TIMER } from './page-timer.js';
import { h, render } from './preact.js';
import { oneOf } from './shape.js';

/** @typedef {import('./candidate-rows.js').ProposalStands} ProposalStands */

/** How many of the things that were put away are kept: a machine tells of fewer. */
const MOST_PUT_AWAY = 200;

/** @type {readonly ProposalStands[]} */
const STANDS = ['open', 'published', 'closed'];

/**
 * What the candidates are given.
 * @typedef {object} CandidatesDeps
 * @property {Window & typeof globalThis} window
 * @property {import('./page-connection.js').PageConnection} connection
 * @property {import('./server-door.js').DoorOptions} door
 * @property {{ now: () => Date }} clock
 * @property {(told: () => void) => () => void} followList tells when the list of proposals was replaced
 * @property {() => void} onSignedOut
 */

/** The proposals that the page shows. @param {HTMLElement} app */
const shownProposals = (app) => [...app.querySelectorAll('[data-region="list"] [data-candidate]')].map((row) => ({
  candidate: row.getAttribute('data-candidate') ?? '',
  place: oneOf(STANDS)(row.getAttribute('data-place'), 'dataset.place'),
}));

/** The keys of what the person took away, kept in this browser. @param {Window} window */
function putAways(window) {
  const { read, keep } = keptText(window, 'yw.candidates-put-away');
  const keys = new Set((read() ?? '').split(' ').filter(Boolean));
  return {
    has: (/** @type {string} */ key) => keys.has(key),
    add: (/** @type {string} */ key) => {
      keys.add(key);
      keep([...keys].slice(-MOST_PUT_AWAY).join(' '));
    },
  };
}

/**
 * Draws the candidates into their element and keeps them current; answers its teardown.
 * @param {HTMLElement} root
 * @param {HTMLElement} app the `.app` element
 * @param {CandidatesDeps} deps
 * @returns {() => void}
 */
export function mountCandidates(root, app, { window, connection, door, clock, followList, onSignedOut }) {
  const { document, navigator } = window;
  const gateway = kanbanGateway(door);
  const putAway = putAways(window);
  const leaving = new AbortController();
  /** @type {import('./candidate-view.js').Question | null} */
  let question = null;
  /** The row that the person was in last. @type {string | null} */
  let lastRow = null;

  const desk = candidateDesk({
    control: () => gateway.control(leaving.signal),
    send: gateway.send,
    read: gateway.candidates,
    newKey: newKeyOf(window),
    timer: PAGE_TIMER,
    hidden: () => document.hidden,
    onChange: () => draw(),
    onSignedOut,
  }, { isReadOnly: root.dataset.writable === undefined });

  /** @type {import('./candidate-view.js').Actions} */
  const actions = {
    toggle(place, { candidate }) {
      const { opened } = desk.state();
      if (candidate === null || (opened?.place === place && opened.candidate === candidate)) {
        desk.close();
      } else {
        desk.open(place, candidate);
      }
    },
    take({ id, host }, row, step) {
      if (step.asks === null) {
        desk.press(id, row, step.want);
      } else {
        question = { place: id, host, row, step, asks: step.asks };
        draw();
      }
    },
    repeat: desk.repeat,
    putAway(key) {
      putAway.add(key);
      desk.drop(key);
    },
    again: desk.again,
    reread: desk.open,
    agree() {
      const agreed = question;
      question = null;
      if (agreed !== null) {
        desk.press(agreed.place, agreed.row, agreed.step.want);
      }
      draw();
    },
    leave() {
      question = null;
      draw();
    },
  };

  /** Keeps the focus near where it was, when what had it is gone. */
  const keepFocus = () => {
    if (isFocusLost()) {
      const row = lastRow === null ? null : document.getElementById(lastRow);
      (row ?? root.querySelector('h2'))?.focus();
    }
  };

  const draw = () => {
    if (leaving.signal.aborted) {
      return;
    }
    const before = document.activeElement;
    const hadFocus = root.contains(before);
    if (hadFocus) {
      lastRow = before?.closest('li')?.querySelector('button.row__t')?.id ?? lastRow;
    }
    render(connected(connection, h(CandidateDeskView, {
      state: desk.state(),
      question,
      isPutAway: putAway.has,
      now: clock.now(),
      copies: navigator.clipboard !== undefined,
      actions,
    })), root);
    root.hidden = root.childElementCount === 0;
    if (hadFocus) {
      keepFocus();
    }
  };

  const look = () => {
    desk.see();
  };
  const readList = () => desk.proposalsAre(shownProposals(app));
  readList();
  look();
  document.addEventListener('visibilitychange', look);
  const part = connection.part(async () => look());
  const leaves = [followList(readList), connection.subscribe(draw), () => part.leave(), () => document.removeEventListener('visibilitychange', look)];

  return () => {
    leaves.forEach((leave) => leave());
    desk.stop();
    leaving.abort();
    render(null, root);
  };
}
