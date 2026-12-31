// @ts-check
/** Why the machine of a run tells nothing now, and how its owner reads the same on that machine. */

import { LISTEN } from './kanban-control.js';
import { SESSION_ENDED } from './kanban-outcomes.js';
import { OLDER_YW } from './kanban-run-ask.js';
import { h } from './preact.js';
import { tr, trOf, trWith } from './translate.js';

/** @typedef {import('./kanban-machine.js').Problem} Problem */
/** @typedef {import('./preact.js').ComponentChildren} Children */

/** How a machine is called whose name is not known. @param {string | null} host */
export const named = (host) => host ?? trOf('a machine whose name is not known', 'its machine');

/** A command to type on a machine. @param {string} command */
const Typed = (command) => h('span', { class: 'mono run__command' }, command);

/** @type {Readonly<Record<Problem, (asked: { host: string, command: string, needsNew: boolean, says: string | null }) => Children>>} */
const WHY = Object.freeze({
  nobody: ({ host, command, needsNew }) => [
    trWith('Nothing listens in the run’s checkout on {host}, so it cannot be asked from here. There, {command} tells the same.', { host, command: Typed(command) }),
    needsNew ? ` ${OLDER_YW}. ` : ' ',
    trWith('To have it listen, run {command} in that checkout.', { command: Typed(LISTEN) }),
  ],
  silent: ({ host }) => tr('Nothing came from {host} in time. It is asked again by itself.', { host }),
  missing: () => tr('The server has no such run of yours.'),
  busy: () => tr('The server was busy with another change. It is asked again by itself.'),
  unsent: () => tr('There was no connection. It is asked again by itself.'),
  refused: ({ host, says }) => says ?? tr('The server does not ask {host} for this now.', { host }),
  failed: () => tr('The server did not answer. It is asked again by itself.'),
  'signed-out': () => SESSION_ENDED,
  'cut-off': () => SESSION_ENDED,
  'given-up': ({ host }) => tr('This page was hidden before {host} answered. It is asked again by itself.', { host }),
});

/**
 * @param {{ why: Problem, host: string | null, command: string, needsNew?: boolean, says?: string | null }} props `command`
 *   tells on the machine what was asked for here, `needsNew` whether an older yw does not know it, and `says` is
 *   why the server refused to ask
 */
export const Unanswered = ({ why, host, command, needsNew = false, says = null }) => h('p', { role: 'status' }, WHY[why]({ host: named(host), command, needsNew, says }));
