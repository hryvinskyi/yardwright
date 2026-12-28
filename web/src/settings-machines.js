// @ts-check
/** The part of the settings that shows the person's machines and has their runs work in another way. */

import { isFocusLost } from './focus-lost.js';
import { ToRun } from './kanban-claim-agents.js';
import { LISTEN } from './kanban-control.js';
import { pairWords } from './kanban-pairs.js';
import { lackOf } from './kanban-start.js';
import { MachineSetup, UNHEARD } from './machine-setup-view.js';
import { h, useLayoutEffect, useRef } from './preact.js';
import { Part } from './settings-part.js';

/** @typedef {import('./kanban-control.js').Known} Known */
/** @typedef {import('./kanban-control.js').Machine} Machine */
/** @typedef {import('./machine-setup-desk.js').SetupDesk} SetupDesk */
/** @typedef {import('./machine-setup-desk.js').Card} Card */

/** How many more runs a machine takes. @param {number} room */
const roomWords = (room) => (room === 0 ? 'Takes no more runs now' : `Takes ${room} more ${room === 1 ? 'run' : 'runs'} now`);

/** Whether how the runs of a machine work can be changed here. @param {{ machine: Machine, desk: SetupDesk, change: { current: HTMLButtonElement | null } }} props */
const Changing = ({ machine, desk, change }) => (machine.showsSetup
  ? h(
    'div',
    { class: 'acts' },
    h('button', {
      type: 'button',
      class: 'btn btn--small',
      ref: change,
      'aria-label': `Change how runs work on ${machine.host} · ${machine.repository}`,
      onClick: () => desk.open(machine).catch((error) => console.error('yw: a machine could not be asked how its runs work', error)),
    }, 'Change…'),
  )
  : h('p', { class: 'hint' }, UNHEARD.old.words, h(ToRun, { remedy: UNHEARD.old.remedy })));

/**
 * A machine: what it is set to, or, while somebody changes that, its form.
 * @param {{ machine: Machine, listens: boolean, card: Card | null, desk: SetupDesk }} props `listens` is
 *   whether it still does: what was typed for one that stopped stays
 */
function MachineCard({ machine, listens, card, desk }) {
  const { listener, host, repository, room, agents } = machine;
  const lack = lackOf(machine);
  const change = useRef(/** @type {HTMLButtonElement | null} */ (null));
  const isOpen = card !== null;
  const wasOpen = useRef(isOpen);
  useLayoutEffect(() => {
    if (wasOpen.current && !isOpen && isFocusLost()) {
      change.current?.focus();
    }
    wasOpen.current = isOpen;
  }, [isOpen]);
  return h(
    'li',
    { class: 'settings__machine' },
    h('h3', {}, `${host} · ${repository}`),
    h('p', { class: 'dim' }, listens ? roomWords(room) : 'Does not listen now'),
    lack === null ? null : h('p', { class: 'field-error' }, `There ${lack.says}, so a run could not open its pull request.`, h(ToRun, { remedy: lack.remedy })),
    isOpen || agents.length === 0 ? null : h('dl', {}, agents.map((pair) => h(
      'div',
      { key: pair.profile ?? '' },
      h('dt', {}, pair.profile ?? 'As the machine is set'),
      h('dd', {}, pairWords(pair).map((line) => h('p', { key: line }, line))),
    ))),
    h('p', { class: 'setup__saved', role: 'status' }, desk.isSaved(listener) ? 'Saved. The runs that begin next work so.' : null),
    isOpen
      ? h(MachineSetup, { id: `setup-${listener}`, listener, card, desk })
      : h(Changing, { machine, desk, change }),
  );
}

/** @type {Readonly<Record<Known['status'], string | null>>} */
const READ = Object.freeze({ reading: 'Looking which of your machines listen…', failed: 'Which of your machines listen is not known now.', shown: null });

/** @param {{ known: Known, desk: SetupDesk }} props */
export function Machines({ known: { status, machines }, desk }) {
  const read = READ[status];
  const opened = desk.opened();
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
      card: opened.find((one) => one.machine.listener === machine.listener)?.card ?? null,
      desk,
    }))),
  );
}
