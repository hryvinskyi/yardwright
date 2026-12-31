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
import { IN_TERMINAL } from './machine-check-view.js';
import { EndedMachines } from './machine-end-view.js';
import { Told, UPDATE, tooOldFor } from './machine-form-view.js';
import { LostMachine } from './machine-lost-view.js';
import { PoolStands } from './machine-pool-view.js';
import { IN_FILES } from './machine-sealed-view.js';
import { h, useLayoutEffect, useRef } from './preact.js';
import { FORMS, NAMES, isChecked, offeredBy, savedWords } from './settings-machine-forms.js';
import { MachinePlace } from './settings-machine-place.js';
import { Part } from './settings-part.js';
import { tr, trCount } from './translate.js';

/** @typedef {import('./kanban-control.js').Known} Known */
/** @typedef {import('./kanban-control.js').Machine} Machine */
/** @typedef {import('./settings-machine-forms.js').Desks} Desks */
/** @typedef {import('./settings-machine-forms.js').FormName} FormName */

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
