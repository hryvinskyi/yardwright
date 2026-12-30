// @ts-check
/**
 * Who works on an item that is claimed on the board: the person, or their agents on one of their
 * machines, which agents there, and by which pipeline. Which machines can start it, why none can, what the form chooses
 * by itself and what it waits for before it is sent; agents get no item whose description the person
 * does not have before them. Pure: the form only draws what is said here.
 */

import { hasInReview } from './kanban-card-work.js';
import { LISTEN, isOpen } from './kanban-control.js';
import { pairStops } from './kanban-pairs.js';
import { fitsPipeline, pipelineStops } from './kanban-pipelines.js';

/** @typedef {import('./kanban-control.js').Machine} Machine */
/** @typedef {import('./kanban-control.js').Known} Known */

/** @typedef {'agents' | 'me'} Who */

/** What changes that a machine cannot be chosen: a command, and where to run it. @typedef {{ words: string, command: string }} Remedy */

/**
 * A machine that listens, and whether it can start the item. One that cannot always says why, and what
 * changes it when a command does.
 * @typedef {{ machine: Machine, fits: true, note: string | null, remedy: null } | { machine: Machine, fits: false, note: string, remedy: Remedy | null }} Fit
 */

/** Why agents cannot be chosen, and what changes it. @typedef {{ words: string, remedy: Remedy | null }} Obstacle */

/**
 * What the form offers, and whether what it offers by has been read.
 * @typedef {{ known: boolean, obstacle: Obstacle | null, machines: readonly Fit[] }} Offer
 */

/**
 * What is chosen in the form; nothing until the machines and the item are read, unless the person
 * chooses. The profile names the agents; `null` for those the machine gives every run. The pipeline
 * names the steps of the run; `null` for those the machine decides on.
 * @typedef {{ who: Who | null, machine: Machine | null, profile: string | null, pipeline: string | null }} Chosen
 */

/** @type {Readonly<Chosen>} */
export const UNCHOSEN = Object.freeze({ who: null, machine: null, profile: null, pipeline: null });

/**
 * What the form offers by: what the board shows, and what was read for the form.
 * @typedef {object} Ground
 * @property {Known} control what the viewer's machines do
 * @property {import('./kanban-brief.js').Brief} brief the item as it was read
 * @property {import('./kanban-cards.js').Card | null} card the item as the board shows it
 * @property {Pick<import('./kanban-cards.js').Board, 'me' | 'taken'>} board
 * @property {readonly string[]} added the areas the person adds to those the item names, and has ticked
 * @property {import('./kanban-pull-names.js').PullName | null} goesOnIn the pull request the run is to go on in
 */

/**
 * The repositories of areas.
 * @param {readonly string[]} areas by their full names
 * @returns {readonly string[]}
 */
export const repositoriesOf = (areas) => [...new Set(areas.map((area) => area.split(':')[0] ?? ''))];

/**
 * Where the work is: in the repositories of the areas the item names, or, when it names none, of those
 * the person adds. The words say whose areas they are.
 * @typedef {{ repositories: readonly string[], areas: string }} Place
 */

/**
 * @param {readonly string[]} named the areas the item names
 * @param {readonly string[]} added
 * @returns {Place}
 */
const placeOf = (named, added) => (named.length > 0
  ? { repositories: repositoriesOf(named), areas: 'The areas of this item' }
  : { repositories: repositoriesOf(added), areas: 'The areas you added' });

/**
 * What a machine that cannot open pull requests lacks, and what changes it.
 * @type {Readonly<Record<import('./kanban-control.js').Lack, { says: string, remedy: Remedy }>>}
 */
export const LACKING = Object.freeze({
  forge_tool: { says: 'gh is not installed', remedy: { words: 'Install the GitHub CLI there, then run:', command: 'gh auth login' } },
  forge_sign_in: { says: 'gh is not signed in', remedy: { words: 'Sign it in there:', command: 'gh auth login' } },
});

/**
 * What a machine lacks to open the pull request of a run, and what changes it; `null` when it lacks
 * nothing.
 * @param {Machine} machine
 */
export const lackOf = ({ lacks: [lack] }) => (lack === undefined ? null : LACKING[lack]);

/**
 * @param {Place} place
 * @returns {(machine: Machine) => Fit}
 */
const fitting = ({ repositories, areas }) => (machine) => {
  if (repositories.length > 0 && !repositories.includes(machine.repository)) {
    return { machine, fits: false, note: `${areas} are in ${repositories.join(' and ')}.`, remedy: null };
  }
  const lack = lackOf(machine);
  if (lack !== null) {
    return { machine, fits: false, note: `There ${lack.says}, so a run could not open its pull request.`, remedy: lack.remedy };
  }
  return { machine, fits: true, note: machine.room === 0 ? 'No room now: it starts once another run there ends.' : null, remedy: null };
};

/** @typedef {import('./kanban-cards.js').TakenArea} TakenArea */

/**
 * The claim that holds an area or waits for it, as said in the middle of a sentence.
 * @param {TakenArea} taken
 * @param {string} me the viewer's handle
 * @returns {string}
 */
export const claimOf = ({ holder, ticket }, me) =>
  `${holder.handle === me ? 'your claim' : `the claim of ${holder.handle}`} for ${ticket.label}`;

/**
 * Who keeps an area from a run; `null` when nobody does, because the run waits until it is handed over.
 * @type {Readonly<Record<import('./kanban-cards.js').Way, (taken: TakenArea, me: string) => string | null>>}
 */
const KEEPS = Object.freeze({
  held: ({ holder, area }) => `${holder.handle} holds ${area}`,
  waited: (taken, me) => `${claimOf(taken, me)} already waits for ${taken.area}`,
  handed_over: () => null,
});

/**
 * Whether an area that is taken is out of a new claim's reach: the claim neither gets it nor waits for
 * it.
 * @param {TakenArea} taken
 * @param {string} me the viewer's handle
 * @returns {boolean}
 */
export const outOfReach = (taken, me) => KEEPS[taken.way](taken, me) !== null;

/**
 * Whether a run takes an area over from the person's own claim of the item: it does when it goes on in the
 * pull request which that claim has in review.
 * @param {Pick<Ground, 'card' | 'goesOnIn' | 'board'>} ground
 * @param {TakenArea} taken
 * @returns {boolean}
 */
export const takesOver = ({ card, goesOnIn, board: { me } }, { way, holder, ticket }) =>
  goesOnIn !== null && card !== null && way === 'held' && holder.handle === me && ticket.title === card.ticket.title
  && hasInReview(card, goesOnIn);

/**
 * Why the person cannot take an item up themselves; `null` when they can: the form opens for one they hold
 * so that agents go on in its pull request.
 * @param {import('./kanban-cards.js').Card | null} card
 * @returns {string | null}
 */
export const heldAlready = (card) => (card?.claim?.mine === true ? 'You hold it already. Choose your agents to go on in its pull request.' : null);

/**
 * Why agents cannot be given an item now; `null` when they can. A run always takes the areas its item
 * names, so one that is kept from it stands in its way.
 * @param {Ground} ground
 * @param {readonly string[]} named the areas the item names
 * @param {Place} place
 * @param {readonly Fit[]} machines
 * @returns {Obstacle | null}
 */
function obstacleOf(ground, named, { repositories }, machines) {
  const { control: { status, orders }, card, board: { me, taken } } = ground;
  if (status !== 'shown') {
    return {
      words: status === 'reading' ? 'Looking which of your machines listen…' : 'Which of your machines listen is not known now.',
      remedy: null,
    };
  }
  const asked = orders.find((order) => order.kind === 'start' && order.item === card?.id && isOpen(order));
  if (asked !== undefined) {
    return { words: `${asked.host} is asked to start it already.`, remedy: null };
  }
  const [kept] = taken.filter((one) => named.includes(one.area) && !takesOver(ground, one)).flatMap((one) => KEEPS[one.way](one, me) ?? []);
  if (kept !== undefined) {
    return { words: `Agents take every area the item names, and ${kept}.`, remedy: null };
  }
  if (machines.some(({ fits }) => fits)) {
    return null;
  }
  const lacking = machines.find(({ remedy }) => remedy !== null);
  if (lacking !== undefined) {
    return { words: `${lacking.machine.host} listens. ${lacking.note}`, remedy: lacking.remedy };
  }
  const wanted = repositories.length === 0 ? '' : ` for ${repositories.join(' or ')}`;
  return { words: `None of your machines listens${wanted}.`, remedy: { words: 'To have one listen, run in its checkout:', command: LISTEN } };
}

/**
 * What the form offers for an item, by its areas as they were read, and until then as the board shows
 * them. An added area that is out of reach is no part of the claim, so it says nothing of where the
 * work is.
 * @param {Ground} ground
 * @returns {Offer}
 */
export function startOffer(ground) {
  const { control, brief, card, board: { me, taken }, added } = ground;
  const named = ((brief.item ?? card)?.areas ?? []).map(({ full }) => full);
  const lost = taken.filter((one) => outOfReach(one, me)).map(({ area }) => area);
  const place = placeOf(named, added.filter((area) => !lost.includes(area)));
  const machines = control.machines.map(fitting(place));
  return {
    known: control.status !== 'reading' && brief.status !== 'reading',
    obstacle: obstacleOf(ground, named, place, machines),
    machines,
  };
}

/**
 * What is chosen once the machines and the item are read: agents when a machine can start the item,
 * with that machine when it is the only one. What is chosen already stays, whatever the machines do
 * meanwhile, so a press on the button never means something else than what was read a moment before.
 * @param {Chosen} chosen
 * @param {Offer} offer
 * @returns {Chosen}
 */
export function settle(chosen, { known, obstacle, machines }) {
  if (!known) {
    return chosen;
  }
  const who = chosen.who ?? (obstacle === null ? 'agents' : 'me');
  const fits = machines.filter((one) => one.fits);
  const only = who === 'agents' && fits.length === 1 ? fits[0]?.machine ?? null : null;
  return { ...chosen, who, machine: chosen.machine ?? only };
}

/**
 * The choice with another machine. The profile stays where that machine names it too, and the pipeline
 * where a run there can follow it.
 * @param {Chosen} chosen
 * @param {Machine} machine
 * @returns {Chosen}
 */
export const onMachine = (chosen, machine) => ({
  ...chosen,
  machine,
  profile: machine.agents.some(({ profile }) => profile === chosen.profile) ? chosen.profile : null,
  pipeline: fitsPipeline(machine.pipelines, chosen.pipeline) ? chosen.pipeline : null,
});

/**
 * Why agents are not given the item yet, by how the read of what it says went.
 * @type {Readonly<Record<import('./kanban-brief.js').Brief['status'], string | null>>}
 */
const NOT_READ = Object.freeze({
  reading: 'Reading what the item says…',
  shown: null,
  missing: 'The item is not in this project any more.',
  failed: 'What the item says could not be read. Close this form and open it again.',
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
    return 'Choose a machine.';
  }
  const listening = machines.find((one) => one.machine.listener === machine.listener);
  if (listening === undefined) {
    return `${machine.host} does not listen any more. Choose another machine.`;
  }
  return listening.fits
    ? pairStops(listening.machine, profile) ?? pipelineStops(listening.machine, pipeline) ?? NOT_READ[brief]
    : `${listening.note} Choose another machine.`;
}
