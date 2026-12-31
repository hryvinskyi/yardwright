// @ts-check
/**
 * Who works on an item that is claimed on the board: the person, or their agents on one of their machines,
 * which agents there, and by which pipeline. What the form chooses by itself of what it offers, and what it
 * waits for before it is sent; agents get no item whose description the person does not have before them.
 * Pure: the form only draws what is said here.
 */

import { lackOf } from './kanban-lacks.js';
import { pairStops } from './kanban-pairs.js';
import { fitsPipeline, pipelineStops } from './kanban-pipelines.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-control.js').Machine} Machine */
/** @typedef {import('./kanban-start.js').Offer} Offer */

/** @typedef {'agents' | 'me'} Who */

/**
 * What is chosen in the form; nothing until the machines and the item are read, unless the person
 * chooses. The profile names the agents; `null` for those the machine gives every run. The pipeline
 * names the steps of the run; `null` for those the machine decides on.
 * @typedef {{ who: Who | null, machine: Machine | null, profile: string | null, pipeline: string | null }} Chosen
 */

/** @type {Readonly<Chosen>} */
export const UNCHOSEN = Object.freeze({ who: null, machine: null, profile: null, pipeline: null });

/**
 * What is chosen once the machines and the item are read: agents when a machine can start the item and lacks
 * nothing, with that machine when it is the only one. One that lacks something is chosen for agents only where
 * the person chose them, for its runs do less. What is chosen already stays, whatever the machines do meanwhile,
 * so a press on the button never means something else than what was read a moment before.
 * @param {Chosen} chosen
 * @param {Offer} offer
 * @returns {Chosen}
 */
export function settle(chosen, { known, obstacle, machines }) {
  if (!known) {
    return chosen;
  }
  const fits = machines.filter((one) => one.fits);
  const whole = fits.filter(({ machine }) => lackOf(machine) === null);
  const who = chosen.who ?? (obstacle === null && whole.length > 0 ? 'agents' : 'me');
  const offered = whole.length > 0 ? whole : fits;
  const only = who === 'agents' && offered.length === 1 ? offered[0]?.machine ?? null : null;
  return { ...chosen, who, machine: chosen.machine ?? only };
}

/**
 * The choice with another machine. The profile stays where that machine names it too, and the pipeline
 * where a run by it can start there.
 * @param {Chosen} chosen
 * @param {Machine} machine
 * @returns {Chosen}
 */
export const onMachine = (chosen, machine) => ({
  ...chosen,
  machine,
  profile: machine.agents.some(({ profile }) => profile === chosen.profile) ? chosen.profile : null,
  pipeline: fitsPipeline(machine, chosen.pipeline) ? chosen.pipeline : null,
});

/**
 * Why agents are not given the item yet, by how the read of what it says went.
 * @type {Readonly<Record<import('./kanban-brief.js').Brief['status'], string | null>>}
 */
const NOT_READ = Object.freeze({
  reading: tr('Reading what the item says…'),
  shown: null,
  missing: tr('The item is not in this project any more.'),
  failed: tr('What the item says could not be read. Close this form and open it again.'),
});

/**
 * Why the form cannot be sent as it is filled; `null` when it can.
 * @param {Chosen} chosen
 * @param {Offer} offer
 * @param {import('./kanban-brief.js').Brief['status']} brief how the read of what the item says went
 * @returns {string | null}
 */
export function startStops({ who, machine, profile, pipeline }, { obstacle, machines }, brief) {
  if (who === 'me') {
    return null;
  }
  if (who === null || obstacle !== null) {
    return obstacle?.words ?? NOT_READ.reading;
  }
  if (machine === null) {
    return tr('Choose a machine.');
  }
  const listening = machines.find((one) => one.machine.listener === machine.listener);
  if (listening === undefined) {
    return tr('{host} does not listen any more. Choose another machine.', { host: machine.host });
  }
  return listening.fits
    ? pairStops(listening.machine, profile) ?? pipelineStops(listening.machine, pipeline) ?? NOT_READ[brief]
    : `${listening.note} ${tr('Choose another machine.')}`;
}
