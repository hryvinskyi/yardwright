// @ts-check
/** Why the machine of a run tells nothing now, and how its owner reads the same on that machine. */

import { LISTEN } from './kanban-control.js';
import { h } from './preact.js';

/** @typedef {import('./kanban-machine.js').Problem} Problem */
/** @typedef {import('./preact.js').ComponentChildren} Children */

/** How a machine is called whose name is not known. @param {string | null} host */
export const named = (host) => host ?? 'its machine';

/** A command to type on a machine. @param {string} command */
const Typed = (command) => h('span', { class: 'mono run__command' }, command);

/** @type {Readonly<Record<Problem, (host: string, command: string, says: string | null) => Children>>} */
const WHY = Object.freeze({
  nobody: (host, command) => [`Nothing listens in the run’s checkout on ${host}, so it cannot be asked from here. There, `, Typed(command), ' tells the same. To have it listen, run ', Typed(LISTEN), ' in that checkout.'],
  silent: (host) => `Nothing came from ${host} in time. It is asked again by itself.`,
  missing: () => 'The server has no such run of yours.',
  refused: (host, _, says) => says ?? `The server does not ask ${host} for this now.`,
  failed: () => 'The server did not answer. It is asked again by itself.',
});

/**
 * @param {{ why: Problem, host: string | null, command: string, says?: string | null }} props `command` tells on the machine
 *   what was asked for here, and `says` is why the server refused to ask
 */
export const Unanswered = ({ why, host, command, says = null }) => h('p', { role: 'status' }, WHY[why](named(host), command, says));
