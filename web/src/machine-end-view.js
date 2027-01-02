// @ts-check
/** What the person reads before a machine listens no more, and what is said once it does not. */

import { SendButton } from './connection-view.js';
import { isFocusLost } from './focus-lost.js';
import { ToRun } from './kanban-claim-agents.js';
import { LISTEN, LISTEN_FOR_COMMANDS } from './kanban-control.js';
import { Told, unheardWhile } from './machine-form-view.js';
import { h, useLayoutEffect, useRef } from './preact.js';
import { tr, trCount } from './translate.js';

/** @typedef {import('./kanban-control.js').Machine} Machine */
/** @typedef {import('./kanban-control.js').Order} Order */
/** @typedef {import('./machine-end-desk.js').Card} Card */
/** @typedef {import('./machine-end-desk.js').EndDesk} EndDesk */

/** The command that has a machine listen as it does now. @param {Machine} machine */
const commandOf = ({ takesCommands }) => (takesCommands ? LISTEN_FOR_COMMANDS : LISTEN);

/** What becomes of the checks and publications of candidates there. @param {string} host @param {Card['candidates']} candidates @returns {readonly string[]} */
function candidateLines(host, candidates) {
  if (candidates === null) {
    return [];
  }
  if (candidates === 'asking') {
    return [tr('Asking {host} whether it checks or publishes a candidate…', { host })];
  }
  if (candidates === 'unknown') {
    return [tr('It is not known whether {host} checks or publishes a candidate. If it does, that goes on to its end.', { host })];
  }
  return [...new Set([
    ...candidates.checks.map((name) => (name === null ? tr('The check of a candidate goes on to its end.') : tr('The check of {name} goes on to its end.', { name }))),
    ...candidates.publications.map((name) => (name === null ? tr('The publication of a candidate goes on to its end.') : tr('The publication of {name} goes on to its end.', { name }))),
  ])];
}

/**
 * What becomes of what is under way there. Another checkout of the machine reaches its runs as well.
 * @param {{ machine: Machine, atWork: number | null, candidates: Card['candidates'], isAlone: boolean }} props
 */
const Goes = ({ machine: { host, resting, takesCommands }, atWork, candidates, isAlone }) => h(
  'ul',
  { class: 'settings__goes' },
  h('li', {}, isAlone
    ? tr('No run can be started, stopped or resumed there from the board until it listens again.')
    : tr('No run can be started in this checkout from the board until it listens again. The other checkouts of {host} go on listening.', { host })),
  atWork === 0 ? null : h('li', {}, atWork === null
    ? tr('The runs at work on {host} go on to their end.', { host })
    : trCount('1 run at work on {host} goes on to its end.', '{count} runs at work on {host} go on to their end.', atWork, { host })),
  ...candidateLines(host, candidates).map((words) => h('li', { key: words }, words)),
  resting.length === 0 || !isAlone ? null : h('li', {}, trCount('1 run rests there, and stays so until then.', '{count} runs rest there, and stay so until then.', resting.length)),
  takesCommands ? h('li', {}, tr('It has another code then. What is typed for it in another tab and not saved cannot be saved any more.')) : null,
);

/** What a request asks for. @type {Readonly<Record<Order['kind'], string>>} */
const WANTS = Object.freeze({
  start: tr('Start a run'),
  stop: tr('Stop its run'),
  resume: tr('Have its run go on'),
  bring_in_base: tr('Bring the base in'),
  publish: tr('Publish what its run left'),
  retarget: tr('Change the target of its pull request'),
  go_on_from: tr('Have its run go on from the new commits'),
});

/**
 * A request that waits. Its item is named by its id until it is known what that is called.
 * @param {{ order: Order, item: { ticket: string, title: string } | undefined, withdraw: (order: Order) => void }} props
 */
function Request({ order, item, withdraw }) {
  const ticket = item?.ticket ?? tr('Item {item}', { item: order.item });
  return h(
    'li',
    {},
    h('p', {}, WANTS[order.kind], ': ', h('a', { class: 'lnk lnk--named', href: `/ui/kanban/items/${order.item}` }, ticket), item === undefined ? null : ` ${item.title}`),
    h(SendButton, {
      type: 'button',
      class: 'btn btn--small',
      'aria-label': tr('Withdraw: {wants}, {item}', { wants: WANTS[order.kind], item: ticket }),
      onClick: () => withdraw(order),
    }, tr('Withdraw')),
  );
}

/** What waits for the machine. @param {{ orders: readonly Order[], items: Card['items'], kept: string | null, withdraw: (order: Order) => void }} props */
const Waiting = ({ orders, items, kept, withdraw }) => [
  orders.length === 0 ? null : h('p', { key: 'says' }, tr('These requests wait for it. They are carried out when it listens again within 12 hours of the request, unless you withdraw them:')),
  orders.length === 0 ? null : h('ul', { key: 'list', class: 'ending__waits' }, orders.map((order) => h(Request, { key: order.id, order, item: items.get(order.item), withdraw }))),
  h('p', { key: 'kept', class: 'form-error', role: 'alert' }, kept),
];

/** @param {{ machine: Machine, card: Card, desk: EndDesk }} props */
export function MachineEnd({ machine, card: { atWork, candidates, items, isAsked, unheard, kept }, desk }) {
  const { listener, host, repository } = machine;
  const group = useRef(/** @type {HTMLDivElement | null} */ (null));
  const orders = desk.waiting(machine);
  // The button of a request that was withdrawn is gone with it.
  useLayoutEffect(() => {
    if (isFocusLost()) {
      group.current?.focus();
    }
  }, [orders.length]);
  const failed = (/** @type {unknown} */ error) => console.error('yw: a machine could not be asked to listen no more', error);
  return h(
    'div',
    { class: 'setup ending', role: 'group', tabIndex: -1, ref: group, 'aria-label': tr('Stop listening on {machine}?', { machine: `${host} · ${repository}` }) },
    h('h4', {}, tr('Stop listening?')),
    h(Goes, { machine, atWork, candidates, isAlone: desk.beside(machine).length === 0 }),
    h(Waiting, { orders, items, kept, withdraw: (order) => desk.withdraw(listener, order).catch(failed) }),
    h('p', { class: 'hint' }, tr('Only its terminal can have it listen again.'), ' ', tr('If a service starts it, it comes back.'), h(ToRun, { remedy: { words: tr('To start it, run in its checkout:'), command: commandOf(machine) } })),
    h('p', { role: 'status' }, isAsked ? tr('Asking it to stop…') : unheard === null ? null : h(Told, { obstacle: unheardWhile(commandOf(machine))[unheard] })),
    h(
      'div',
      { class: 'acts' },
      h(SendButton, {
        type: 'button',
        class: 'btn btn--bad',
        'aria-disabled': isAsked ? 'true' : undefined,
        onClick: () => {
          desk.agree(listener).catch(failed);
        },
      }, tr('Stop listening')),
      h('button', { type: 'button', class: 'btn', onClick: () => desk.close(listener) }, isAsked ? tr('Close') : tr('Cancel')),
    ),
  );
}

/** What is said of a machine that is asked to end once its window is closed. @param {{ children: import('./preact.js').ComponentChildren }} props */
function Said({ children }) {
  const element = useRef(/** @type {HTMLParagraphElement | null} */ (null));
  // The card that had the focus is gone with the machine.
  useLayoutEffect(() => {
    if (isFocusLost()) {
      element.current?.focus();
    }
  }, []);
  return h('p', { role: 'status', tabIndex: -1, ref: element }, children);
}

/** @param {Machine} machine */
const named = ({ host, repository }) => ({ machine: `${host} · ${repository}` });

/** What became of a machine that said it ends. @param {Machine} machine @param {boolean | null} isBack */
const endedWords = (machine, isBack) => {
  if (isBack === null) {
    return tr('{machine} stopped. Whether it listens again is not known now.', named(machine));
  }
  return isBack
    ? tr('{machine} stopped, and listens again: a service or somebody started it.', named(machine))
    : [tr('{machine} listens no more.', named(machine)), h(ToRun, { remedy: { words: tr('To have it listen again, run in its checkout:'), command: commandOf(machine) } })];
};

/** The machines that were asked to end, and what came of it. @param {{ desk: EndDesk }} props */
export const EndedMachines = ({ desk }) => [
  ...desk.ended().map(({ machine, isBack }) => h(Said, { key: machine.listener, children: endedWords(machine, isBack) })),
  ...desk.missed().map(({ machine, why }) => h(Said, {
    key: machine.listener,
    children: [tr('You asked {machine} to stop listening.', named(machine)), ' ', h(Told, { obstacle: unheardWhile(commandOf(machine))[why] })],
  })),
];
