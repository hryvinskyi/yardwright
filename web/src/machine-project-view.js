// @ts-check
/** What is open for a machine in the settings while the person looks at its project and takes commands of it for the runs. */

import { withSignsShown } from './hidden-signs.js';
import { Refusal } from './kanban-form-sending.js';
import { IN_THE_WAY } from './machine-commands-view.js';
import { WITHOUT_FILE } from './machine-form-view.js';
import { Project } from './machine-project-fields.js';
import { isShown } from './machine-project-form.js';
import { NotOpen, ReadFirst, SealedForm, SealedWhy, obstacleOf, obstaclesOf } from './machine-sealed-view.js';
import { h } from './preact.js';
import { tr, trCount } from './translate.js';

/** @typedef {import('./machine-project-desk.js').ProjectDesk} ProjectDesk */
/** @typedef {import('./machine-project-desk.js').Card} Card */

/** What says in the terminal of the machine why there is nothing to show here. */
const LOOK = 'yw init --look';

const OBSTACLES = obstaclesOf({
  what: tr('commands'),
  file: '.git/yw/run.toml',
  own: {
    unusable: WITHOUT_FILE.unusable,
    no_look: { words: tr('The machine could not look at its project: Git failed there, or took too long.'), remedy: { words: tr('To see why, run in its checkout:'), command: LOOK } },
    answers_unread: { words: tr('What was left out there before cannot be read, so nothing is taken from here.'), remedy: { words: tr('This says what is wrong with it:'), command: LOOK } },
    too_long: { words: tr('There is more in this project than an answer to this page holds.'), remedy: { words: tr('Look at it in the checkout of the machine:'), command: 'yw init' } },
  },
});

/** The rows of a file that only the person at the machine changes. @param {{ rows: string }} props */
const ByHand = ({ rows }) => h(
  ReadFirst,
  { of: rows, says: tr('Not saved. The file is written in a way that only you change. Put these rows into its .git/yw/run.toml, each in the place of the one with its name, if there is one:') },
  h('pre', { class: 'settings__text', tabIndex: 0 }, withSignsShown(rows)),
);

/** Why nothing was saved. @param {{ id: string, listener: string, unsaved: import('./machine-project-desk.js').Unsaved, isPlaceShown: boolean, desk: ProjectDesk }} props */
const Why = ({ id, listener, unsaved, isPlaceShown, desk }) => {
  switch (unsaved.is) {
    case 'by_hand':
      return h(ByHand, { rows: unsaved.rows });
    case 'moved':
      return h(Refusal, { why: tr('Not saved. The project or its settings changed after you opened this. Above is how they stand now, with what you chose: look it over, then save again.') });
    case 'rest_in_file':
      return h(Refusal, { why: tr('Not saved. The project or its settings changed after you opened this, and nothing of what you chose is left to save.') });
    default:
      return h(SealedWhy, { id, listener, desk, unsaved, isShown: isPlaceShown, obstacle: obstacleOf(OBSTACLES, unsaved), whys: IN_THE_WAY });
  }
};

/** @type {ReadonlyMap<string, string>} */
const NOTHING_SAID = new Map();

/** The form. @param {{ id: string, listener: string, card: Extract<Card, { kind: 'form' }>, desk: ProjectDesk }} props */
const ProjectForm = ({ id, listener, card, desk }) => {
  const { form, unsaved } = card;
  const { files, folder } = form.standing;
  const refused = unsaved?.is === 'field' ? unsaved : null;
  const filling = {
    id,
    form,
    says: NOTHING_SAID,
    refused,
    type: (/** @type {(typed: import('./machine-project-form.js').Typed) => import('./machine-project-form.js').Typed} */ change) => desk.type(listener, change),
  };
  return h(SealedForm, {
    id,
    listener,
    desk,
    label: tr('The project there'),
    says: [
      trCount('yw looked at 1 file in {folder}.', 'yw looked at {count} files in {folder}.', files, { folder: withSignsShown(folder) }),
      tr('What you tick is written into .git/yw/run.toml there, and the runs that begin next execute it as you.'),
    ].join(' '),
    card,
    refused,
    isNewToOlder: false,
    why: unsaved === null ? null : h(Why, { id, listener, desk, unsaved, isPlaceShown: refused !== null && isShown(form, refused.place) }),
    children: h(Project, { filling }),
  });
};

/**
 * What is open for the project of a machine.
 * @param {{ id: string, listener: string, card: Card, desk: ProjectDesk }} props
 */
export const MachineProject = ({ id, listener, card, desk }) => (card.kind === 'form' ? h(ProjectForm, { id, listener, card, desk }) : h(NotOpen, {
  id,
  listener,
  desk,
  card,
  obstacle: card.kind === 'reading' ? null : OBSTACLES.now[card.why],
  waits: tr('Having the machine look at its project…'),
}));
