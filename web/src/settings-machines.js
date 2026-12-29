// @ts-check
/** The part of the settings that shows the person's machines and has their runs work, and execute, something else. */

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
import { h, useLayoutEffect, useRef } from './preact.js';
import { Part } from './settings-part.js';

/** @typedef {import('./kanban-control.js').Known} Known */
/** @typedef {import('./kanban-control.js').Machine} Machine */
/** @typedef {import('./machine-setup-desk.js').SetupDesk} SetupDesk */

/**
 * What of a machine is changed here: how its runs work, the commands they execute, and the worktrees they
 * work in.
 * @typedef {{
 *   setups: SetupDesk,
 *   commands: import('./machine-commands-desk.js').CommandsDesk,
 *   pools: import('./machine-pool-desk.js').PoolDesk,
 * }} Desks
 */

/** @typedef {keyof Desks} FormName */

/**
 * What is said of each form where it is not open: on its button, of what the button does on a machine, and
 * once it was saved.
 * @type {Readonly<Record<FormName, { button: string, does: string, saved: string }>>}
 */
const FORMS = Object.freeze({
  setups: { button: 'Change…', does: 'Change how runs work', saved: 'Saved. The runs that begin next work so.' },
  commands: { button: 'Commands…', does: 'Change the commands', saved: 'Saved. The runs that begin next use these commands.' },
  pools: { button: 'Worktrees…', does: 'Change the worktrees', saved: 'Saved. The runs that begin next work in this pool.' },
});

const NAMES = /** @type {readonly FormName[]} */ (Object.keys(FORMS));

/** How many more runs a machine takes. @param {number} room */
const roomWords = (room) => (room === 0 ? 'Takes no more runs now' : `Takes ${room} more ${room === 1 ? 'run' : 'runs'} now`);

/** The button of a form, to which the focus comes back. @typedef {{ current: HTMLButtonElement | null }} Opener */

/**
 * What of a machine can be changed here, one at a time: opening one takes away what was said of the others.
 * @param {{ machine: Machine, desks: Desks, openers: Readonly<Record<FormName, Opener>> }} props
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
        desks[other].unsay(listener);
      }
    }
    desks[name].open(machine).catch((error) => console.error('yw: a machine could not be asked what can be changed there', error));
  };
  return [
    h('div', { class: 'acts', key: 'acts' }, NAMES.filter((name) => takesCommands || name === 'setups').map((name) => h('button', {
      key: name,
      type: 'button',
      class: 'btn btn--small',
      ref: openers[name],
      'aria-label': `${FORMS[name].does} on ${host} · ${repository}`,
      onClick: () => open(name),
    }, FORMS[name].button))),
    takesCommands ? null : h('p', { class: 'hint', key: 'files' }, h(Told, { obstacle: IN_FILES })),
  ];
};

/** What was saved last. @param {Desks} desks @param {string} listener */
const savedWords = (desks, listener) => {
  const saved = NAMES.find((name) => desks[name].isSaved(listener));
  return saved === undefined ? null : FORMS[saved].saved;
};

/** What is open for a machine. @template C @param {readonly { machine: Machine, card: C }[]} opened @param {string} listener */
const cardOf = (opened, listener) => opened.find(({ machine }) => machine.listener === listener)?.card ?? null;

/**
 * A machine: what it is set to, or, while somebody changes that, the form.
 * @param {{ machine: Machine, listens: boolean, desks: Desks }} props `listens` is whether it still does:
 *   what was typed for one that stopped stays
 */
function MachineCard({ machine, listens, desks }) {
  const { listener, host, repository, room, agents } = machine;
  const lack = lackOf(machine);
  const setup = cardOf(desks.setups.opened(), listener);
  const commands = cardOf(desks.commands.opened(), listener);
  const pool = cardOf(desks.pools.opened(), listener);
  const stands = desks.pools.pool(listener);
  const openers = {
    setups: useRef(/** @type {HTMLButtonElement | null} */ (null)),
    commands: useRef(/** @type {HTMLButtonElement | null} */ (null)),
    pools: useRef(/** @type {HTMLButtonElement | null} */ (null)),
  };
  /** Which form is open. @type {FormName | null} */
  const open = setup !== null ? 'setups' : commands !== null ? 'commands' : pool !== null ? 'pools' : null;
  const wasOpen = useRef(open);
  useLayoutEffect(() => {
    if (wasOpen.current !== null && open === null && isFocusLost()) {
      openers[wasOpen.current].current?.focus();
    }
    wasOpen.current = open;
  }, [open]);
  return h(
    'li',
    { class: 'settings__machine' },
    h('h3', {}, `${host} · ${repository}`),
    h('p', { class: 'dim' }, listens ? roomWords(room) : 'Does not listen now'),
    lack === null ? null : h('p', { class: 'field-error' }, `There ${lack.says}, so a run could not open its pull request.`, h(ToRun, { remedy: lack.remedy })),
    open !== null || agents.length === 0 ? null : h('dl', {}, agents.map((pair) => h(
      'div',
      { key: pair.profile ?? '' },
      h('dt', {}, pair.profile ?? 'As the machine is set'),
      h('dd', {}, pairWords(pair).map((line) => h('p', { key: line }, line))),
    ))),
    h('p', { class: 'setup__saved', role: 'status' }, savedWords(desks, listener)),
    setup === null ? null : h(MachineSetup, { key: 'setup', id: `setup-${listener}`, listener, card: setup, desk: desks.setups }),
    commands === null ? null : h(MachineCommands, { key: 'commands', id: `commands-${listener}`, listener, card: commands, desk: desks.commands }),
    pool === null ? null : h(MachinePool, { key: 'pool', id: `pool-${listener}`, listener, card: pool, desk: desks.pools }),
    open !== null || stands === null ? null : h(PoolStands, { key: 'stands', pool: stands }),
    open === null ? h(Changing, { key: 'changing', machine, desks, openers }) : null,
  );
}

/** @type {Readonly<Record<Known['status'], string | null>>} */
const READ = Object.freeze({ reading: 'Looking which of your machines listen…', failed: 'Which of your machines listen is not known now.', shown: null });

/** @param {{ known: Known, desks: Desks }} props */
export function Machines({ known: { status, machines }, desks }) {
  const read = READ[status];
  const opened = [...desks.setups.opened(), ...desks.commands.opened(), ...desks.pools.opened()];
  const isGone = (/** @type {Machine} */ { listener }) => !machines.some((one) => one.listener === listener);
  const shown = [...machines, ...opened.map(({ machine }) => machine).filter(isGone)];
  return h(
    Part,
    {
      id: 'settings-machines',
      title: 'My machines',
      says: 'What the checkouts that listen say of themselves. Only you see them here, and only you change them.',
    },
    read === null ? null : h('p', { role: 'status' }, read),
    status === 'shown' && shown.length === 0
      ? h('p', {}, 'None of your machines listens.', h(ToRun, { remedy: { words: 'To have one listen, run in its checkout:', command: LISTEN } }))
      : null,
    h('ul', { class: 'settings__machines' }, shown.map((machine) => h(MachineCard, {
      key: machine.listener,
      machine,
      listens: !isGone(machine),
      desks,
    }))),
  );
}
