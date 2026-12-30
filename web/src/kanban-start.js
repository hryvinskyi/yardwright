// @ts-check
/**
 * What the form of a claim offers: on which of the person's machines their agents can start the item, and
 * why they can on none. Pure: the form only draws what is said here.
 */

import { hasInReview } from './kanban-card-work.js';
import { LISTEN, isOpen } from './kanban-control.js';
import { tr, trAnyOf, trList } from './translate.js';

/** @typedef {import('./kanban-control.js').Machine} Machine */
/** @typedef {import('./kanban-control.js').Known} Known */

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
 * the person adds. The words say whose areas are there.
 * @typedef {{ repositories: readonly string[], words: string }} Place
 */

/**
 * @param {readonly string[]} named the areas the item names
 * @param {readonly string[]} added
 * @returns {Place}
 */
function placeOf(named, added) {
  if (named.length > 0) {
    const repositories = repositoriesOf(named);
    return { repositories, words: tr('The areas of this item are in {repositories}.', { repositories: trList(repositories) }) };
  }
  const repositories = repositoriesOf(added);
  return { repositories, words: tr('The areas you added are in {repositories}.', { repositories: trList(repositories) }) };
}

/**
 * What a machine that cannot open pull requests lacks: said beside its name, or `of` it by its name with the
 * words of the remedy, and what changes it.
 * @type {Readonly<Record<import('./kanban-control.js').Lack, { says: string, of: (host: string) => string, remedy: Remedy }>>}
 */
export const LACKING = Object.freeze({
  forge_tool: {
    says: tr('There gh is not installed, so a run could not open its pull request.'),
    of: (host) => tr('{host} listens, but gh is not installed. Install the GitHub CLI there, then run:', { host }),
    remedy: { words: tr('Install the GitHub CLI there, then run:'), command: 'gh auth login' },
  },
  forge_sign_in: {
    says: tr('There gh is not signed in, so a run could not open its pull request.'),
    of: (host) => tr('{host} listens, but gh is not signed in. Sign it in there:', { host }),
    remedy: { words: tr('Sign it in there:'), command: 'gh auth login' },
  },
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
const fitting = ({ repositories, words }) => (machine) => {
  if (repositories.length > 0 && !repositories.includes(machine.repository)) {
    return { machine, fits: false, note: words, remedy: null };
  }
  const lack = lackOf(machine);
  if (lack !== null) {
    return { machine, fits: false, note: lack.says, remedy: lack.remedy };
  }
  return { machine, fits: true, note: machine.room === 0 ? tr('No room now: it starts once another run there ends.') : null, remedy: null };
};

/** @typedef {import('./kanban-cards.js').TakenArea} TakenArea */

/**
 * The claim that holds an area or waits for it, as said in the middle of a sentence.
 * @param {TakenArea} taken
 * @param {string} me the viewer's handle
 * @returns {string}
 */
export const claimOf = ({ holder, ticket: { label } }, me) => (holder.handle === me
  ? tr('your claim for {label}', { label })
  : tr('the claim of {handle} for {label}', { handle: holder.handle, label }));

/**
 * Who keeps an area from a run; `null` when nobody does, because the run waits until it is handed over.
 * @type {Readonly<Record<import('./kanban-cards.js').Way, (taken: TakenArea, me: string) => string | null>>}
 */
const KEEPS = Object.freeze({
  held: ({ holder, area }) => tr('{handle} holds {area}', { handle: holder.handle, area }),
  waited: (taken, me) => tr('{claim} already waits for {area}', { claim: claimOf(taken, me), area: taken.area }),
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
export const heldAlready = (card) => (card?.claim?.mine === true ? tr('You hold it already. Choose your agents to go on in its pull request.') : null);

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
      words: status === 'reading' ? tr('Looking which of your machines listen…') : tr('Which of your machines listen is not known now.'),
      remedy: null,
    };
  }
  const asked = orders.find((order) => order.kind === 'start' && order.item === card?.id && isOpen(order));
  if (asked !== undefined) {
    return { words: tr('{host} is asked to start it already.', { host: asked.host }), remedy: null };
  }
  const [kept] = taken.filter((one) => named.includes(one.area) && !takesOver(ground, one)).flatMap((one) => KEEPS[one.way](one, me) ?? []);
  if (kept !== undefined) {
    return { words: tr('Agents take every area the item names, and {kept}.', { kept }), remedy: null };
  }
  if (machines.some(({ fits }) => fits)) {
    return null;
  }
  const lacking = machines.find(({ remedy }) => remedy !== null);
  if (lacking !== undefined) {
    return { words: `${tr('{host} listens.', { host: lacking.machine.host })} ${lacking.note}`, remedy: lacking.remedy };
  }
  const words = repositories.length === 0
    ? tr('None of your machines listens.')
    : tr('None of your machines listens for {repositories}.', { repositories: trAnyOf(repositories) });
  return { words, remedy: { words: tr('To have one listen, run in its checkout:'), command: LISTEN } };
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
