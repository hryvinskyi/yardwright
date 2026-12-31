// @ts-check
/**
 * The part of the settings that shows the person's machines, has their runs work, and execute, something else,
 * has a machine look itself over, and has one listen no more.
 */

import { runsOn } from './agents-place.js';
import { isFocusLost } from './focus-lost.js';
import { ToRun } from './kanban-claim-agents.js';
import { LISTEN } from './kanban-control.js';
import { lackOf } from './kanban-lacks.js';
import { pairWords } from './kanban-pairs.js';
import { IN_TERMINAL, MachineCheck } from './machine-check-view.js';
import { MachineCommands } from './machine-commands-view.js';
import { EndedMachines, MachineEnd } from './machine-end-view.js';
import { Told, UPDATE, tooOldFor } from './machine-form-view.js';
import { LostMachine } from './machine-lost-view.js';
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
 * What is done with a machine here: how its runs work is changed, the commands they execute, the worktrees they
 * work in and what their agents are given; it looks itself over; and it listens no more.
 * @typedef {{
 *   setups: import('./machine-setup-desk.js').SetupDesk,
 *   commands: import('./machine-commands-desk.js').CommandsDesk,
 *   pools: import('./machine-pool-desk.js').PoolDesk,
 *   tools: import('./machine-tools-desk.js').ToolsDesk,
 *   checks: import('./machine-check-desk.js').CheckDesk,
 *   ends: import('./machine-end-desk.js').EndDesk,
 * }} Desks
 */

/** @typedef {keyof Desks} FormName */

/**
 * What a button of the card opens there: what it says, and says that it does on a machine; which machines it is
 * offered for; and what the card does with it. `saved` is what is said once a form was saved.
 * @typedef {{
 *   button: string,
 *   does: string,
 *   saved: string | null,
 *   isOffered: (machine: Machine) => boolean,
 *   machines: (desks: Desks) => readonly Machine[],
 *   isOpen: (desks: Desks, listener: string) => boolean,
 *   open: (desks: Desks, machine: Machine) => Promise<void>,
 *   unsay: (desks: Desks, listener: string) => void,
 *   isSaved: (desks: Desks, listener: string) => boolean,
 *   draw: (desks: Desks, machine: Machine) => import('./preact.js').ComponentChildren,
 * }} Form
 */

/**
 * What the card of a machine asks of every desk.
 * @template C
 * @typedef {{
 *   opened: () => readonly { machine: Machine, card: C }[],
 *   open: (machine: Machine) => Promise<void>,
 * }} Desk
 */

/** What it asks of one that saves something besides. @typedef {{ unsay: (listener: string) => void, isSaved: (listener: string) => boolean }} Saving */

/**
 * What opens for a kind of desk, whose card and desk only it and its own view know.
 * @template C
 * @template {Desk<C>} D
 * @param {Pick<Form, 'button' | 'does' | 'isOffered'> & {
 *   id: string,
 *   deskIn: (desks: Desks) => D,
 *   view: (props: { key: string, id: string, listener: string, card: C, desk: D }, machine: Machine) => import('./preact.js').ComponentChildren,
 * }} props `id` is what the ids of its elements begin with
 * @returns {Form}
 */
const opens = ({ id, deskIn, view, ...words }) => {
  /** @param {Desks} desks @param {string} listener */
  const cardOf = (desks, listener) => deskIn(desks).opened().find(({ machine }) => machine.listener === listener)?.card ?? null;
  return Object.freeze({
    ...words,
    saved: null,
    machines: (desks) => deskIn(desks).opened().map(({ machine }) => machine),
    isOpen: (desks, listener) => cardOf(desks, listener) !== null,
    open: (desks, machine) => deskIn(desks).open(machine),
    unsay: () => {},
    isSaved: () => false,
    draw: (desks, machine) => {
      const { listener } = machine;
      const card = cardOf(desks, listener);
      return card === null ? null : view({ key: id, id: `${id}-${listener}`, listener, card, desk: deskIn(desks) }, machine);
    },
  });
};

/**
 * One that saves something.
 * @template C
 * @template {Desk<C> & Saving} D
 * @param {Parameters<typeof opens<C, D>>[0] & { saved: string }} props
 * @returns {Form}
 */
const form = ({ saved, ...props }) => Object.freeze({
  ...opens(props),
  saved,
  unsay: (/** @type {Desks} */ desks, /** @type {string} */ listener) => props.deskIn(desks).unsay(listener),
  isSaved: (/** @type {Desks} */ desks, /** @type {string} */ listener) => props.deskIn(desks).isSaved(listener),
});

/** Whether only the code of its terminal stands before what a machine executes. @param {Machine} machine */
const isSealed = ({ takesCommands }) => takesCommands;

/** Whether a machine looks itself over for whoever has that code. @param {Machine} machine */
const isChecked = ({ takesCommands, endsAndChecks }) => takesCommands && endsAndChecks;

/** What opens, in the order of the buttons. @type {Readonly<Record<FormName, Form>>} */
const FORMS = Object.freeze({
  setups: form({
    id: 'setup', button: tr('Change…'), does: tr('Change how runs work'), saved: tr('Saved. The runs that begin next work so.'), isOffered: () => true, deskIn: ({ setups }) => setups, view: (props, machine) => h(MachineSetup, { ...props, hasTools: isSealed(machine) }),
  }),
  commands: form({
    id: 'commands', button: tr('Commands…'), does: tr('Change the commands'), saved: tr('Saved. The runs that begin next use these commands.'), isOffered: isSealed, deskIn: ({ commands }) => commands, view: (props) => h(MachineCommands, props),
  }),
  pools: form({
    id: 'pool', button: tr('Worktrees…'), does: tr('Change the worktrees'), saved: tr('Saved. The runs that begin next work in this pool.'), isOffered: isSealed, deskIn: ({ pools }) => pools, view: (props) => h(MachinePool, props),
  }),
  tools: form({
    id: 'tools', button: tr('Agent tools…'), does: tr('Change what the agents get'), saved: tr('Saved. The runs that begin next give their agents this.'), isOffered: isSealed, deskIn: ({ tools }) => tools, view: (props) => h(MachineTools, props),
  }),
  checks: opens({
    id: 'check', button: tr('Check this machine…'), does: tr('Check what a run needs'), isOffered: isChecked, deskIn: ({ checks }) => checks, view: (props) => h(MachineCheck, props),
  }),
  ends: Object.freeze({
    ...opens({
      id: 'end', button: tr('Stop listening…'), does: tr('Stop listening'), isOffered: ({ endsAndChecks }) => endsAndChecks, deskIn: ({ ends }) => ends, view: ({ key, card, desk }, machine) => h(MachineEnd, { key, card, desk, machine }),
    }),
    unsay: (/** @type {Desks} */ { ends }, /** @type {string} */ listener) => ends.unsay(listener),
  }),
});

const NAMES = /** @type {readonly FormName[]} */ (Object.keys(FORMS));

/** What is offered for a machine. @param {Machine} machine */
const offeredBy = (machine) => NAMES.filter((name) => FORMS[name].isOffered(machine));

/** How many more runs a machine takes. @param {number} room */
const roomWords = (room) => (room === 0 ? tr('Takes no more runs now') : trCount('Takes 1 more run now', 'Takes {count} more runs now', room));

/** The buttons of the card, to which the focus comes back. @typedef {{ current: Partial<Record<FormName, HTMLButtonElement | null>> }} Openers */

/**
 * What can be done with a machine here, one at a time: opening one takes away what was said of the others.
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
    isChecked(machine) ? null : h('p', { class: 'hint', key: 'terminal' }, h(Told, { obstacle: IN_TERMINAL })),
  ];
};

/** What was saved last. @param {Desks} desks @param {string} listener */
const savedWords = (desks, listener) => {
  const saved = NAMES.find((name) => FORMS[name].isSaved(desks, listener));
  return saved === undefined ? null : FORMS[saved].saved;
};

/** Which yw listens there, and how it is brought up to date. @param {{ machine: Machine }} props */
const Version = ({ machine: { version, newerVersion } }) => (version === null
  ? null
  : h('p', { class: 'dim' }, `yw ${version}`, newerVersion === null
    ? null
    : [' · ', h('b', {}, tr('{version} is out.', { version: newerVersion })), h(ToRun, { remedy: { words: tr('To get it, run there:'), command: UPDATE } })]));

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
    h(Version, { machine }),
    h(MachinePlace, { machine, places }),
    lack === null ? null : h('p', { class: 'field-error' }, lack.says, h(ToRun, { remedy: lack.remedy })),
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

/** @param {{ known: Known, account: import('./account.js').Account, desks: Desks, places: import('./settings-machine-place.js').Places }} props */
export function Machines({ known: { status, machines }, account, desks, places }) {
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
    h(EndedMachines, { desk: desks.ends }),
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
    h(LostMachine, { account }),
  );
}
