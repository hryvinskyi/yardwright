// @ts-check
/** The part of the settings that shows the person's machines and has their runs work, and execute, something else. */

import { runsOn } from './agents-place.js';
import { isFocusLost } from './focus-lost.js';
import { ToRun } from './kanban-claim-agents.js';
import { LISTEN } from './kanban-control.js';
import { pairWords } from './kanban-pairs.js';
import { lackOf } from './kanban-start.js';
import { MachineCommands } from './machine-commands-view.js';
import { Told, tooOldFor } from './machine-form-view.js';
import { MachinePool, PoolStands } from './machine-pool-view.js';
import { IN_FILES } from './machine-sealed-view.js';
import { MachineSetup } from './machine-setup-view.js';
import { MachineTools } from './machine-tools-view.js';
import { h, useLayoutEffect, useRef } from './preact.js';
import { MachinePlace } from './settings-machine-place.js';
import { Part } from './settings-part.js';
import { tr, trCount } from './translate.js';

/** @typedef {import('./kanban-control.js').Known} Known */
/** @typedef {import('./kanban-control.js').Machine} Machine */

/**
 * What of a machine is changed here: how its runs work, the commands they execute, the worktrees they work in,
 * and what their agents are given.
 * @typedef {{
 *   setups: import('./machine-setup-desk.js').SetupDesk,
 *   commands: import('./machine-commands-desk.js').CommandsDesk,
 *   pools: import('./machine-pool-desk.js').PoolDesk,
 *   tools: import('./machine-tools-desk.js').ToolsDesk,
 * }} Desks
 */

/** @typedef {keyof Desks} FormName */

/**
 * A form: what is said of it where it is not open, on its button, of what the button does on a machine, and once
 * it was saved; whether only the code of the machine opens it; and what the card of a machine does with it.
 * @typedef {{
 *   button: string,
 *   does: string,
 *   saved: string,
 *   isSealed: boolean,
 *   machines: (desks: Desks) => readonly Machine[],
 *   isOpen: (desks: Desks, listener: string) => boolean,
 *   open: (desks: Desks, machine: Machine) => Promise<void>,
 *   unsay: (desks: Desks, listener: string) => void,
 *   isSaved: (desks: Desks, listener: string) => boolean,
 *   draw: (desks: Desks, machine: Machine) => import('./preact.js').ComponentChildren,
 * }} Form
 */

/**
 * What the card of a machine asks of a desk.
 * @template C
 * @typedef {{
 *   opened: () => readonly { machine: Machine, card: C }[],
 *   open: (machine: Machine) => Promise<void>,
 *   unsay: (listener: string) => void,
 *   isSaved: (listener: string) => boolean,
 * }} Desk
 */

/**
 * A form of a kind, whose card and desk only it and its own view know.
 * @template C
 * @template {Desk<C>} D
 * @param {Pick<Form, 'button' | 'does' | 'saved' | 'isSealed'> & {
 *   id: string,
 *   deskIn: (desks: Desks) => D,
 *   view: (props: { key: string, id: string, listener: string, card: C, desk: D }, offered: readonly FormName[]) => import('./preact.js').ComponentChildren,
 * }} props `id` is what the ids of its elements begin with, and `offered` are the forms that the machine can be
 *   changed with
 * @returns {Form}
 */
const form = ({ id, deskIn, view, ...words }) => {
  /** @param {Desks} desks @param {string} listener */
  const cardOf = (desks, listener) => deskIn(desks).opened().find(({ machine }) => machine.listener === listener)?.card ?? null;
  return Object.freeze({
    ...words,
    machines: (desks) => deskIn(desks).opened().map(({ machine }) => machine),
    isOpen: (desks, listener) => cardOf(desks, listener) !== null,
    open: (desks, machine) => deskIn(desks).open(machine),
    unsay: (desks, listener) => deskIn(desks).unsay(listener),
    isSaved: (desks, listener) => deskIn(desks).isSaved(listener),
    draw: (desks, machine) => {
      const { listener } = machine;
      const card = cardOf(desks, listener);
      return card === null ? null : view({ key: id, id: `${id}-${listener}`, listener, card, desk: deskIn(desks) }, offeredBy(machine));
    },
  });
};

/** The forms, in the order of their buttons. @type {Readonly<Record<FormName, Form>>} */
const FORMS = Object.freeze({
  setups: form({
    id: 'setup', button: tr('Change…'), does: tr('Change how runs work'), saved: tr('Saved. The runs that begin next work so.'), isSealed: false, deskIn: ({ setups }) => setups, view: (props, offered) => h(MachineSetup, { ...props, hasTools: offered.includes('tools') }),
  }),
  commands: form({
    id: 'commands', button: tr('Commands…'), does: tr('Change the commands'), saved: tr('Saved. The runs that begin next use these commands.'), isSealed: true, deskIn: ({ commands }) => commands, view: (props) => h(MachineCommands, props),
  }),
  pools: form({
    id: 'pool', button: tr('Worktrees…'), does: tr('Change the worktrees'), saved: tr('Saved. The runs that begin next work in this pool.'), isSealed: true, deskIn: ({ pools }) => pools, view: (props) => h(MachinePool, props),
  }),
  tools: form({
    id: 'tools', button: tr('Agent tools…'), does: tr('Change what the agents get'), saved: tr('Saved. The runs that begin next give their agents this.'), isSealed: true, deskIn: ({ tools }) => tools, view: (props) => h(MachineTools, props),
  }),
});

const NAMES = /** @type {readonly FormName[]} */ (Object.keys(FORMS));

/** The forms that a machine can be changed with. @param {Machine} machine */
const offeredBy = ({ takesCommands }) => NAMES.filter((name) => takesCommands || !FORMS[name].isSealed);

/** How many more runs a machine takes. @param {number} room */
const roomWords = (room) => (room === 0 ? tr('Takes no more runs now') : trCount('Takes 1 more run now', 'Takes {count} more runs now', room));

/** The buttons of the forms, to which the focus comes back. @typedef {{ current: Partial<Record<FormName, HTMLButtonElement | null>> }} Openers */

/**
 * What of a machine can be changed here, one at a time: opening one takes away what was said of the others.
 * @param {{ machine: Machine, desks: Desks, openers: Openers }} props
 */
const Changing = ({ machine, desks, openers }) => {
  const { listener, host, repository, showsSetup, takesCommands } = machine;
  if (!showsSetup) {
    return h('p', { class: 'hint' }, h(Told, { obstacle: tooOldFor(LISTEN) }));
  }
  /** @param {FormName} name */
  const open = (name) => {
    for (const other of NAMES) {
      if (other !== name) {
        FORMS[other].unsay(desks, listener);
      }
    }
    FORMS[name].open(desks, machine).catch((error) => console.error('yw: a machine could not be asked what can be changed there', error));
  };
  return [
    h('div', { class: 'acts', key: 'acts' }, offeredBy(machine).map((name) => h('button', {
      key: name,
      type: 'button',
      class: 'btn btn--small',
      ref: (/** @type {HTMLButtonElement | null} */ button) => {
        openers.current[name] = button;
      },
      'aria-label': tr('{does} on {machine}', { does: FORMS[name].does, machine: `${host} · ${repository}` }),
      onClick: () => open(name),
    }, FORMS[name].button))),
    takesCommands ? null : h('p', { class: 'hint', key: 'files' }, h(Told, { obstacle: IN_FILES })),
  ];
};

/** What was saved last. @param {Desks} desks @param {string} listener */
const savedWords = (desks, listener) => {
  const saved = NAMES.find((name) => FORMS[name].isSaved(desks, listener));
  return saved === undefined ? null : FORMS[saved].saved;
};

/**
 * A machine: what it is set to, or, while somebody changes that, the form.
 * @param {{ machine: Machine, listens: boolean, desks: Desks, places: import('./settings-machine-place.js').Places }} props `listens` is whether it still does:
 *   what was typed for one that stopped stays
 */
function MachineCard({ machine, listens, desks, places }) {
  const { listener, id, host, repository, room, agents } = machine;
  const lack = lackOf(machine);
  const stands = desks.pools.pool(listener);
  const openers = useRef(/** @type {Openers['current']} */ ({}));
  const open = NAMES.find((name) => FORMS[name].isOpen(desks, listener)) ?? null;
  const wasOpen = useRef(open);
  useLayoutEffect(() => {
    if (wasOpen.current !== null && open === null && isFocusLost()) {
      openers.current[wasOpen.current]?.focus();
    }
    wasOpen.current = open;
  }, [open]);
  return h(
    'li',
    { class: 'settings__machine' },
    h('h3', {}, `${host} · ${repository}`),
    h('p', { class: 'dim' }, listens ? roomWords(room) : tr('Does not listen now'), ' · ', h('a', { class: 'mini', href: runsOn(id) }, tr('Runs on {host}', { host }))),
    h(MachinePlace, { machine, places }),
    lack === null ? null : h('p', { class: 'field-error' }, tr('There {says}, so a run could not open its pull request.', { says: lack.says }), h(ToRun, { remedy: lack.remedy })),
    open !== null || agents.length === 0 ? null : h('dl', {}, agents.map((pair) => h(
      'div',
      { key: pair.profile ?? '' },
      h('dt', {}, pair.profile ?? tr('As the machine is set')),
      h('dd', {}, pairWords(pair).map((line) => h('p', { key: line }, line))),
    ))),
    h('p', { class: 'setup__saved', role: 'status' }, savedWords(desks, listener)),
    NAMES.map((name) => FORMS[name].draw(desks, machine)),
    open !== null || stands === null ? null : h(PoolStands, { key: 'stands', pool: stands }),
    open === null ? h(Changing, { key: 'changing', machine, desks, openers }) : null,
  );
}

/** @type {Readonly<Record<Known['status'], string | null>>} */
const READ = Object.freeze({ reading: tr('Looking which of your machines listen…'), failed: tr('Which of your machines listen is not known now.'), shown: null });

/** @param {{ known: Known, desks: Desks, places: import('./settings-machine-place.js').Places }} props */
export function Machines({ known: { status, machines }, desks, places }) {
  const read = READ[status];
  const isGone = (/** @type {Machine} */ { listener }) => !machines.some((one) => one.listener === listener);
  const shown = [...machines, ...NAMES.flatMap((name) => FORMS[name].machines(desks)).filter(isGone)];
  return h(
    Part,
    {
      id: 'settings-machines',
      title: tr('My machines'),
      says: tr('What the checkouts that listen say of themselves. Only you see them here, and only you change them.'),
    },
    read === null ? null : h('p', { role: 'status' }, read),
    status === 'shown' && shown.length === 0
      ? [
        h('p', {}, tr('None of your machines listens.'), h(ToRun, { remedy: { words: tr('To have one listen, run in its checkout:'), command: LISTEN } })),
        h('p', {}, h('a', { class: 'lnk lnk--help', href: '/ui/help/machines' }, tr('How a machine listens'))),
      ]
      : null,
    h('ul', { class: 'settings__machines' }, shown.map((machine) => h(MachineCard, {
      key: machine.listener,
      machine,
      listens: !isGone(machine),
      desks,
      places,
    }))),
  );
}
