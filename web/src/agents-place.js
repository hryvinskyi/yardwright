// @ts-check
/**
 * What the page of the agents shows, and the address that says so: the office, or the list of the runs,
 * whose, on which machine, which of them, in what order and with what words. A list can so be reloaded, sent to somebody
 * and gone back to. What an address says in no way known here reads as if it said nothing.
 */

/** @typedef {'office' | 'runs'} View */
/** @typedef {'mine' | 'all'} Whose */
/** @typedef {'all' | 'waits' | 'works' | 'over' | 'archived'} Show */
/** @typedef {'changed' | 'started' | 'name'} Sort */

/**
 * @typedef {object} Place
 * @property {View} view
 * @property {Whose} whose the viewer's runs, or everybody's
 * @property {string} machine the id of the viewer's machine whose runs alone are shown; `''` for every machine
 * @property {Show} show
 * @property {Sort} sort
 * @property {string} q the words that each run shown has; `''` for all of them
 */

/** What stands there at first, which an address does not say. @type {Readonly<Place>} */
export const FIRST = Object.freeze({ view: 'office', whose: 'mine', machine: '', show: 'all', sort: 'changed', q: '' });

/** @type {readonly View[]} */
const VIEWS = ['office', 'runs'];

/** @type {readonly Whose[]} */
export const WHOSE = Object.freeze(/** @type {const} */ (['mine', 'all']));

/** @type {readonly Show[]} */
export const SHOWS = Object.freeze(/** @type {const} */ (['all', 'waits', 'works', 'over', 'archived']));

/** @type {readonly Sort[]} */
export const SORTS = Object.freeze(/** @type {const} */ (['changed', 'started', 'name']));

/** The page's own path. */
const PATH = '/ui/agents';

/**
 * @template {string} T
 * @param {readonly T[]} names
 * @param {string | null} value
 * @param {T} first
 * @returns {T}
 */
const known = (names, value, first) => names.find((name) => name === value) ?? first;

/**
 * @param {string} href an absolute address
 * @returns {Place}
 */
export function placeOf(href) {
  const { searchParams: said } = new URL(href);
  return {
    view: known(VIEWS, said.get('view'), FIRST.view),
    whose: known(WHOSE, said.get('whose'), FIRST.whose),
    machine: said.get('machine') ?? FIRST.machine,
    show: known(SHOWS, said.get('show'), FIRST.show),
    sort: known(SORTS, said.get('sort'), FIRST.sort),
    q: said.get('q') ?? FIRST.q,
  };
}

/** What a place asks for beside the view, for an address of the page and of the list alike. @param {Place} place @returns {[string, string][]} */
export const askedOf = ({ whose, machine, show, sort, q }) => Object.entries({ whose, machine, show, sort, q: q.trim() })
  .filter(([name, value]) => value !== Object.entries(FIRST).find(([field]) => field === name)?.[1]);

/**
 * The address of a place, from the root of this service. The office shows everybody, whatever the list
 * is narrowed to.
 * @param {Place} place
 * @returns {string}
 */
export const addressOf = (place) => (place.view === 'office'
  ? PATH
  : `${PATH}?${new URLSearchParams([['view', place.view], ...askedOf(place)])}`);

/** What of a place leaves runs out, without which the list shows all there are. @type {Readonly<Pick<Place, 'machine' | 'show' | 'q'>>} */
export const ALL_RUNS = Object.freeze({ machine: FIRST.machine, show: FIRST.show, q: FIRST.q });

/** Whether a place leaves runs out. @param {Place} place */
export const narrows = ({ machine, show, q }) => machine !== ALL_RUNS.machine || show !== ALL_RUNS.show || q.trim() !== ALL_RUNS.q;

/** The address of the viewer's runs on a machine of theirs. @param {string} machine its id */
export const runsOn = (machine) => addressOf({ ...FIRST, view: 'runs', machine });
