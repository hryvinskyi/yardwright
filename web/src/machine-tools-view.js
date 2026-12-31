// @ts-check
/** What is open for a machine in the settings while the person reads and changes what its agents are given. */

import { LISTEN_FOR_COMMANDS } from './kanban-control.js';
import { WITHOUT_FILE } from './machine-form-view.js';
import { LED_BY_AN_OLDER_YW, NotOpen, SealedForm, SealedWhy, obstacleOf, obstaclesOf } from './machine-sealed-view.js';
import { Agents } from './machine-tools-agents.js';
import { isNewToOlder, isShown } from './machine-tools-form.js';
import { fileSays } from './machine-tools-moved.js';
import { Servers } from './machine-tools-servers.js';
import { h } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./machine-tools-desk.js').ToolsDesk} ToolsDesk */
/** @typedef {import('./machine-tools-desk.js').Card} Card */

const OBSTACLES = obstaclesOf({
  what: tr('agent tools'),
  file: '.git/yw/run.toml',
  own: {
    no_file: WITHOUT_FILE.no_file,
    unusable: {
      words: tr('What .git/yw/run.toml says there cannot be used, or is more than this form holds. The terminal where {command} runs says which.', { command: LISTEN_FOR_COMMANDS }),
      remedy: null,
    },
  },
});

/** What is said of the runs in the way of a change. @type {Readonly<Record<import('./machine-tools.js').WhyInTheWay, import('./machine-sealed-view.js').WhyInTheWay>>} */
const IN_THE_WAY = Object.freeze({
  holds_variable: {
    which: tr('An agent of these runs has a variable that this change takes away, or empties while a header is sent with it:'),
    becomes: tr('A run at work ends and publishes as ever. One that was interrupted or waits for a person does not go on until the variable is back in the file, with a value where a header is sent with it.'),
  },
  holds_server: {
    which: tr('An agent of these runs sends a header to a tool server that this change removes, or gives another address or other headers:'),
    becomes: tr('A run at work ends and publishes as ever. One that was interrupted or waits for a person does not go on until that address and those headers are back in the file.'),
  },
  led_by_an_older_yw: LED_BY_AN_OLDER_YW,
});

/** The form. @param {{ id: string, listener: string, card: Extract<Card, { kind: 'form' }>, desk: ToolsDesk }} props */
const ToolsForm = ({ id, listener, card, desk }) => {
  const { form, unsaved } = card;
  const refused = unsaved?.is === 'field' ? unsaved : null;
  const filling = {
    id,
    form,
    says: fileSays(form),
    refused,
    type: (/** @type {(typed: import('./machine-tools-form.js').TypedTools) => import('./machine-tools-form.js').TypedTools} */ change) => desk.type(listener, change),
  };
  const isPlaceShown = refused !== null && isShown(form, refused.place);
  return h(SealedForm, {
    id,
    listener,
    desk,
    label: tr('What the agents get there'),
    says: tr('Kept in .git/yw/run.toml of that checkout. A change holds for the runs that begin next, also for those started in its terminal.'),
    card,
    refused,
    isNewToOlder: isNewToOlder(form),
    why: unsaved === null ? null : h(SealedWhy, { id, listener, desk, unsaved, isShown: isPlaceShown, obstacle: obstacleOf(OBSTACLES, unsaved), whys: IN_THE_WAY }),
    children: [h(Servers, { key: 'servers', filling }), h(Agents, { key: 'agents', filling })],
  });
};

/**
 * What is open for what the agents of a machine are given.
 * @param {{ id: string, listener: string, card: Card, desk: ToolsDesk }} props
 */
export const MachineTools = ({ id, listener, card, desk }) => (card.kind === 'form' ? h(ToolsForm, { id, listener, card, desk }) : h(NotOpen, {
  id,
  listener,
  desk,
  card,
  obstacle: card.kind === 'reading' ? null : OBSTACLES.now[card.why],
  waits: tr('Asking the machine what its agents get…'),
}));
