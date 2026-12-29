// @ts-check
/** What is open for a machine in the settings while the person reads and changes its commands. */

import { Commands } from './machine-commands-fields.js';
import { isNewToOlder, isShown } from './machine-commands-form.js';
import { fileSays } from './machine-commands-moved.js';
import { WITHOUT_FILE } from './machine-form-view.js';
import { NotOpen, SealedForm, SealedWhy, obstacleOf, obstaclesOf } from './machine-sealed-view.js';
import { h } from './preact.js';

/** @typedef {import('./machine-commands-desk.js').CommandsDesk} CommandsDesk */
/** @typedef {import('./machine-commands-desk.js').Card} Card */

const OBSTACLES = obstaclesOf({ what: 'commands', file: '.git/yw/run.toml', own: WITHOUT_FILE });

/**
 * What is said of the runs in the way of a change. The machine does not tell whether one that compares the
 * commands is at work now, so what becomes of it is said for both cases.
 * @type {Readonly<Record<import('./machine-commands.js').RunInTheWay['why'], import('./machine-sealed-view.js').WhyInTheWay>>}
 */
const IN_THE_WAY = Object.freeze({
  compares: {
    which: 'These runs compare the commands with those they began with:',
    becomes: 'A run at work that comes to publish with these commands in the file ends without a pull request: its work stays on its branch, and putting the commands back does not revive it. A run that was interrupted or waits for a person goes on once the commands are again what it began with.',
  },
  led_by_an_older_yw: {
    which: 'An older yw leads these runs, and it cannot read the file after this change:',
    becomes: 'One that comes to publish with such a file ends without a pull request: its work stays on its branch.',
  },
});

/** The form. @param {{ id: string, listener: string, card: Extract<Card, { kind: 'form' }>, desk: CommandsDesk }} props */
const CommandsForm = ({ id, listener, card, desk }) => {
  const { form, unsaved } = card;
  const refused = unsaved?.is === 'field' ? unsaved : null;
  const filling = {
    id,
    form,
    says: fileSays(form),
    refused,
    type: (/** @type {(typed: import('./machine-commands-form.js').TypedParts) => import('./machine-commands-form.js').TypedParts} */ change) => desk.type(listener, change),
  };
  const isPlaceShown = refused !== null && isShown(form.typed, refused.place);
  return h(SealedForm, {
    id,
    listener,
    desk,
    label: 'Commands of the runs there',
    says: 'Kept in .git/yw/run.toml of that checkout. They run there as you. A change holds for the runs that begin next, also for those started in its terminal.',
    card,
    refused,
    isNewToOlder: isNewToOlder(form),
    why: unsaved === null ? null : h(SealedWhy, { id, listener, desk, unsaved, isShown: isPlaceShown, obstacle: obstacleOf(OBSTACLES, unsaved), whys: IN_THE_WAY }),
    children: h(Commands, { filling }),
  });
};

/**
 * What is open for the commands of a machine.
 * @param {{ id: string, listener: string, card: Card, desk: CommandsDesk }} props
 */
export const MachineCommands = ({ id, listener, card, desk }) => (card.kind === 'form' ? h(CommandsForm, { id, listener, card, desk }) : h(NotOpen, {
  id,
  listener,
  desk,
  card,
  obstacle: card.kind === 'reading' ? null : OBSTACLES.now[card.why],
  waits: 'Asking the machine for its commands…',
}));
