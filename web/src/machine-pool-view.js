// @ts-check
/**
 * What is open for a machine in the settings while the person makes or changes its pool of worktrees, and
 * how far those are once the form is saved.
 */

import { ToRun } from './kanban-claim-agents.js';
import { Field } from './kanban-form-parts.js';
import { IN_FILE } from './machine-form-words.js';
import { fileSays, isCommand, isRequired, withText } from './machine-pool-form.js';
import { LABELS, hintOf, placeholderOf, standsSaid } from './machine-pool-words.js';
import { NotOpen, ReadFirst, SealedForm, SealedWhy, obstacleOf, obstaclesOf } from './machine-sealed-view.js';
import { Group, Notes, TextBox, idAt, told } from './machine-setup-fields.js';
import { h } from './preact.js';
import { tr, trWith } from './translate.js';

/** @typedef {import('./machine-pool.js').Field} PoolField */
/** @typedef {import('./machine-pool.js').Held} Held */
/** @typedef {import('./machine-pool-desk.js').PoolDesk} PoolDesk */
/** @typedef {import('./machine-pool-desk.js').Pool} Pool */
/** @typedef {import('./machine-pool-desk.js').Card} Card */

const OBSTACLES = obstaclesOf({
  what: tr('worktrees'),
  file: '.git/yw/worktrees.toml',
  own: {
    unusable: {
      words: tr('What .git/yw/worktrees.toml says there cannot be used, so it is put right on the machine first.'),
      remedy: { words: tr('This says what is wrong with it:'), command: 'yw worktree list' },
    },
  },
});

/** What is said of the runs in the way of a pool. @type {Readonly<Record<import('./machine-pool.js').RunInTheWay['why'], import('./machine-sealed-view.js').WhyInTheWay>>} */
const IN_THE_WAY = Object.freeze({
  own_tree: {
    which: tr('These runs work in trees of their own:'),
    becomes: tr('With a pool every run works in a worktree of it. A run at work that comes to publish then ends without a pull request: its work stays on its branch. A run that was interrupted or waits for a person cannot go on while there is a pool.'),
  },
});

/** Why a change takes worktrees from who holds them. @type {Readonly<Record<Held['field'], string>>} */
const TAKES = Object.freeze({
  root: tr('With another folder this is another pool, and the worktrees of this one are left. Somebody holds these:'),
  prefix: tr('With another name this is another pool, and the worktrees of this one are left. Somebody holds these:'),
  count: tr('A smaller pool loses its last worktrees. Somebody holds these:'),
});

/** The worktrees that somebody holds, and what lets go of each. @param {{ worktrees: readonly Held[] }} props */
const StillHeld = ({ worktrees }) => h(
  ReadFirst,
  { of: worktrees, says: tr('Not saved. Worktrees are in use.') },
  /** @type {Held['field'][]} */ (Object.keys(TAKES)).map((field) => ({ field, of: worktrees.filter((one) => one.field === field) })).filter(({ of }) => of.length > 0).map(({ field, of }) => [
    h('p', { key: field }, TAKES[field]),
    of.map(({ name, holder }) => h(
      'p',
      { key: name },
      h('span', { class: 'mono' }, name),
      `: ${holder}.`,
      h(ToRun, { remedy: { words: tr('To release it, run there:'), command: `yw worktree release ${name}` } }),
    )),
  ]),
  h('p', {}, tr('Wait until they are free, or release those in which nobody works any more. Then save again.')),
);

/** How far the worktrees of a machine are, and where the last change left those there were before. @param {{ pool: Pool }} props */
export const PoolStands = ({ pool }) => {
  const { words, remedy } = standsSaid(pool);
  return [
    h('p', { key: 'far', role: 'status' }, words, h(ToRun, { remedy })),
    pool.leftIn === null ? null : h('p', { key: 'left' }, trWith('The worktrees there were before are not deleted. They stay in {folder}', {
      folder: h('span', { class: 'mono' }, pool.leftIn),
    })),
  ];
};

/**
 * One field.
 * @param {{ filling: import('./machine-setup-fields.js').Beside, form: import('./machine-pool-form.js').PoolForm, place: PoolField, type: (text: string) => void }} props
 */
const PoolSpot = ({ filling, form: { standing, typed }, place, type }) => {
  const value = typed[place];
  const isLong = isCommand(place);
  const box = value === null
    ? [h('output', { ...told(filling, place, true), class: 'setup__closed', tabIndex: -1 }, IN_FILE), h(Notes, { filling, place })]
    : h(TextBox, {
      filling,
      place,
      named: { 'aria-required': isRequired(place, standing) ? 'true' : undefined, inputmode: place === 'count' ? 'numeric' : undefined },
      hinted: true,
      value,
      placeholder: placeholderOf(place, standing.defaults),
      isLong,
      isMono: place !== 'count',
      type,
    });
  return h(Field, {
    id: idAt(filling, place),
    label: LABELS[place],
    hint: hintOf(place, standing.defaults, value !== null),
    children: isLong ? h('div', { class: 'setup__words' }, box) : box,
  });
};

/** The fields that belong together. @type {readonly { title: string, places: readonly PoolField[] }[]} */
const GROUPS = Object.freeze([
  { title: tr('The worktrees'), places: ['count', 'prepare', 'reset'] },
  { title: tr('While one is free'), places: ['idle', 'idle_after'] },
  { title: tr('Where and what they are'), places: ['root', 'prefix', 'base'] },
]);

/** The form. @param {{ id: string, listener: string, card: Extract<Card, { kind: 'form' }>, desk: PoolDesk }} props */
const PoolForm = ({ id, listener, card, desk }) => {
  const { form, unsaved } = card;
  const refused = unsaved?.is === 'field' ? unsaved : null;
  const filling = { id, says: fileSays(form), refused };
  const pool = desk.pool(listener);
  const why = unsaved === null ? null : unsaved.is === 'held'
    ? h(StillHeld, { worktrees: unsaved.worktrees })
    : h(SealedWhy, { id, listener, desk, unsaved, isShown: true, obstacle: obstacleOf(OBSTACLES, unsaved), whys: IN_THE_WAY });
  return h(SealedForm, {
    id,
    listener,
    desk,
    label: tr('The pool of worktrees there'),
    says: tr('Kept in .git/yw/worktrees.toml of that checkout. The commands run there as you.'),
    card,
    refused,
    isNewToOlder: false,
    why,
    children: [
      form.standing.fields === null ? h('p', { key: 'none' }, tr('This checkout has no pool yet, so each run makes a tree of its own. Once you save one here, runs work in its worktrees instead. The machine prepares those after you save, and that can take long.')) : null,
      pool === null ? null : h(PoolStands, { key: 'stands', pool }),
      GROUPS.map(({ title, places }) => h(Group, { key: title, title }, places.map((place) => h(PoolSpot, {
        key: place,
        filling,
        form,
        place,
        type: (text) => desk.type(listener, (typed) => withText(typed, place, text)),
      })))),
    ],
  });
};

/**
 * What is open for the pool of a machine.
 * @param {{ id: string, listener: string, card: Card, desk: PoolDesk }} props
 */
export const MachinePool = ({ id, listener, card, desk }) => (card.kind === 'form' ? h(PoolForm, { id, listener, card, desk }) : h(NotOpen, {
  id,
  listener,
  desk,
  card,
  obstacle: card.kind === 'reading' ? null : OBSTACLES.now[card.why],
  waits: tr('Asking the machine for its worktrees…'),
}));
