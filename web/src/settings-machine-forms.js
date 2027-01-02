// @ts-check
/** What opens for a machine in the settings: the buttons of its card, and what each of them shows there. */

import { MachineCheck } from './machine-check-view.js';
import { MachineCommands } from './machine-commands-view.js';
import { MachineEnd } from './machine-end-view.js';
import { MachinePipelines } from './machine-pipelines-view.js';
import { MachinePool } from './machine-pool-view.js';
import { ProjectSaved } from './machine-project-fields.js';
import { MachineProject } from './machine-project-view.js';
import { MachineSetup } from './machine-setup-view.js';
import { MachineTools } from './machine-tools-view.js';
import { h } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-control.js').Machine} Machine */

/**
 * What is done with a machine here: how its runs work is changed, the commands they execute, the orders of steps
 * they follow, the worktrees they work in and what their agents are given; what its project proposes is taken; it looks itself over; and it
 * listens no more.
 * @typedef {{
 *   setups: import('./machine-setup-desk.js').SetupDesk,
 *   commands: import('./machine-commands-desk.js').CommandsDesk,
 *   pipelines: import('./machine-pipelines-desk.js').PipelinesDesk,
 *   pools: import('./machine-pool-desk.js').PoolDesk,
 *   tools: import('./machine-tools-desk.js').ToolsDesk,
 *   projects: import('./machine-project-desk.js').ProjectDesk,
 *   checks: import('./machine-check-desk.js').CheckDesk,
 *   ends: import('./machine-end-desk.js').EndDesk,
 * }} Desks
 */

/** @typedef {keyof Desks} FormName */

/**
 * What a button of the card opens there: what it says, and says that it does on a machine; which machines it is
 * offered for; and what the card does with it. `saved` is what is said while a form was saved last.
 * @typedef {{
 *   button: string,
 *   does: string,
 *   isOffered: (machine: Machine) => boolean,
 *   machines: (desks: Desks) => readonly Machine[],
 *   isOpen: (desks: Desks, listener: string) => boolean,
 *   open: (desks: Desks, machine: Machine) => Promise<void>,
 *   unsay: (desks: Desks, listener: string) => void,
 *   saved: (desks: Desks, listener: string) => import('./preact.js').ComponentChildren,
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
    machines: (desks) => deskIn(desks).opened().map(({ machine }) => machine),
    isOpen: (desks, listener) => cardOf(desks, listener) !== null,
    open: (desks, machine) => deskIn(desks).open(machine),
    unsay: () => {},
    saved: () => null,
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
 * @param {Parameters<typeof opens<C, D>>[0] & { saved: (desk: D, listener: string) => import('./preact.js').ComponentChildren }} props
 * @returns {Form}
 */
const form = ({ saved, ...props }) => Object.freeze({
  ...opens(props),
  unsay: (/** @type {Desks} */ desks, /** @type {string} */ listener) => props.deskIn(desks).unsay(listener),
  saved: (/** @type {Desks} */ desks, /** @type {string} */ listener) => {
    const desk = props.deskIn(desks);
    return desk.isSaved(listener) ? saved(desk, listener) : null;
  },
});

/** Whether only the code of its terminal stands before what a machine executes. @param {Machine} machine */
const isSealed = ({ takesCommands }) => takesCommands;

/** Whether a machine looks itself over for whoever has that code. @param {Machine} machine */
export const isChecked = ({ takesCommands, endsAndChecks }) => takesCommands && endsAndChecks;

/** What opens, in the order of the buttons. @type {Readonly<Record<FormName, Form>>} */
export const FORMS = Object.freeze({
  setups: form({
    id: 'setup', button: tr('Change…'), does: tr('Change how runs work'), saved: () => tr('Saved. The runs that begin next work so.'), isOffered: () => true, deskIn: ({ setups }) => setups, view: (props, machine) => h(MachineSetup, { ...props, hasTools: isSealed(machine) }),
  }),
  commands: form({
    id: 'commands', button: tr('Commands…'), does: tr('Change the commands'), saved: () => tr('Saved. The runs that begin next use these commands.'), isOffered: isSealed, deskIn: ({ commands }) => commands, view: (props) => h(MachineCommands, props),
  }),
  pipelines: opens({
    id: 'pipelines', button: tr('Pipelines…'), does: tr('Look at the pipelines'), isOffered: isSealed, deskIn: ({ pipelines }) => pipelines, view: (props) => h(MachinePipelines, props),
  }),
  pools: form({
    id: 'pool', button: tr('Worktrees…'), does: tr('Change the worktrees'), saved: () => tr('Saved. The runs that begin next work in this pool.'), isOffered: isSealed, deskIn: ({ pools }) => pools, view: (props) => h(MachinePool, props),
  }),
  tools: form({
    id: 'tools', button: tr('Agent tools…'), does: tr('Change what the agents get'), saved: () => tr('Saved. The runs that begin next give their agents this.'), isOffered: isSealed, deskIn: ({ tools }) => tools, view: (props) => h(MachineTools, props),
  }),
  projects: form({
    id: 'project', button: tr('Look at the project…'), does: tr('Look at the project'), isOffered: isSealed, deskIn: ({ projects }) => projects, view: (props) => h(MachineProject, props),
    saved: (desk, listener) => h(ProjectSaved, { before: desk.savedForm(listener)?.standing ?? { hasSettings: true, base: null } }),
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

/** All of them, in that order. */
export const NAMES = /** @type {readonly FormName[]} */ (Object.keys(FORMS));

/** What is offered for a machine. @param {Machine} machine */
export const offeredBy = (machine) => NAMES.filter((name) => FORMS[name].isOffered(machine));

/** What was saved last. @param {Desks} desks @param {string} listener */
export const savedWords = (desks, listener) => NAMES.map((name) => FORMS[name].saved(desks, listener)).find((words) => words !== null) ?? null;
