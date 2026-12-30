// @ts-check
/** Why the machine of a run tells nothing now, and how its owner reads the same on that machine. */

import { LISTEN } from './kanban-control.js';
import { SESSION_ENDED } from './kanban-outcomes.js';
import { OLDER_YW } from './kanban-run-ask.js';
import { h } from './preact.js';

/** @typedef {import('./kanban-machine.js').Problem} Problem */
/** @typedef {import('./preact.js').ComponentChildren} Children */

/** How a machine is called whose name is not known. @param {string | null} host */
export const named = (host) => host ?? 'its machine';

/** A command to type on a machine. @param {string} command */
const Typed = (command) => h('span', { class: 'mono run__command' }, command);

/** @type {Readonly<Record<Problem, (asked: { host: string, command: string, needsNew: boolean, says: string | null }) => Children>>} */
const WHY = Object.freeze({
  nobody: ({ host, command, needsNew }) => [
    `Nothing listens in the run’s checkout on ${host}, so it cannot be asked from here. There, `,
    Typed(command),
    ` tells the same.${needsNew ? ` ${OLDER_YW}.` : ''} To have it listen, run `,
    Typed(LISTEN),
    ' in that checkout.',
  ],
  silent: ({ host }) => `Nothing came from ${host} in time. It is asked again by itself.`,
  missing: () => 'The server has no such run of yours.',
  busy: () => 'The server was busy with another change. It is asked again by itself.',
  unsent: () => 'There was no connection. It is asked again by itself.',
  refused: ({ host, says }) => says ?? `The server does not ask ${host} for this now.`,
  failed: () => 'The server did not answer. It is asked again by itself.',
  'signed-out': () => SESSION_ENDED,
  'cut-off': () => SESSION_ENDED,
  'given-up': ({ host }) => `This page was hidden before ${host} answered. It is asked again by itself.`,
});

/**
 * @param {{ why: Problem, host: string | null, command: string, needsNew?: boolean, says?: string | null }} props `command`
 *   tells on the machine what was asked for here, `needsNew` whether an older yw does not know it, and `says` is
 *   why the server refused to ask
 */
export const Unanswered = ({ why, host, command, needsNew = false, says = null }) => h('p', { role: 'status' }, WHY[why]({ host: named(host), command, needsNew, says }));
