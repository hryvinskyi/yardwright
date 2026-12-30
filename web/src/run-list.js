// @ts-check
/** The list of the runs (`GET /ui/api/runs`), parsed, and how it is asked for. */

import { askedOf } from './agents-place.js';
import { moment, person, ticket } from './kanban-references.js';
import { standing } from './kanban-runs.js';
import { runMarks } from './run-marks.js';
import { count, flag, id, list, nullable, record, text } from './shape.js';

/**
 * A run in the list.
 * @typedef {object} ListedRun
 * @property {string} run its key
 * @property {import('./kanban-references.js').Person} holder who runs it
 * @property {boolean} mine whether that is the viewer
 * @property {string | null} name what they call it
 * @property {import('./kanban-runs.js').Standing} standing
 * @property {{ id: number, ticket: import('./kanban-references.js').Named, title: string } | null} item the
 *   one it was started for; `null` when nothing is left of it
 * @property {number} moreItems how many more it works on
 * @property {Date} started
 * @property {Date} changed when its machine last said something of it
 * @property {import('./run-marks.js').RunMarks | null} marks what the viewer keeps of it, when it is theirs
 */

/**
 * @typedef {object} RunList
 * @property {boolean} writable whether anything can be changed: not in a project that moved away or is to be deleted
 * @property {readonly ListedRun[]} runs
 * @property {boolean} more whether there are more of them than were asked for
 * @property {number} unseen how many of the viewer's runs are new to them, whatever was asked for
 * @property {import('./kanban-runs.js').RunMachine | null} machine the one asked for, while a run of the viewer's works there
 */

/** What is asked of the list: the runs of a place, and how many at most. @typedef {{ place: import('./agents-place.js').Place, limit: number }} Asked */

/** How many runs are shown at first, and how many more each time. */
export const PAGE = 50;

/** The most the server lists. */
export const MOST = 500;

/** The longest words to look for, in characters. */
export const LONGEST_WORDS = 200;

/** @type {import('./shape.js').Parse<ListedRun>} */
const listedRun = (value, path) => {
  const raw = record(value, path);
  return {
    run: text(raw.run, `${path}.run`),
    holder: person(raw.holder, `${path}.holder`),
    mine: flag(raw.mine, `${path}.mine`),
    name: nullable(text)(raw.name, `${path}.name`),
    standing: standing(raw, path),
    item: nullable((one, at) => {
      const item = record(one, at);
      return { id: id(item.id, `${at}.id`), ticket: ticket(item.ticket, `${at}.ticket`), title: text(item.title, `${at}.title`) };
    })(raw.item, `${path}.item`),
    moreItems: count(raw.more_items, `${path}.more_items`),
    started: moment(raw.started_at, `${path}.started_at`),
    changed: moment(raw.reported_at, `${path}.reported_at`),
    marks: nullable(runMarks)(raw.marks, `${path}.marks`),
  };
};

/**
 * @param {unknown} value the server's answer
 * @returns {RunList}
 * @throws {import('./shape.js').ContractError}
 */
export function parseRunList(value) {
  const raw = record(value, '$');
  return {
    writable: flag(raw.writable, '$.writable'),
    runs: list(listedRun)(raw.runs, '$.runs'),
    more: flag(raw.more, '$.more'),
    unseen: count(raw.new, '$.new'),
    machine: nullable((one, at) => {
      const machine = record(one, at);
      return { id: text(machine.id, `${at}.id`), host: text(machine.host, `${at}.host`) };
    })(raw.machine, '$.machine'),
  };
}

/**
 * The path of a list, under the door of the board.
 * @param {Asked} asked
 * @returns {string}
 */
export const listPath = ({ place, limit }) => `/runs?${new URLSearchParams([...askedOf(place), ['limit', String(limit)]])}`;

/** What a run goes by: the name its member gave it, or its item. @param {ListedRun} run @returns {string} */
export const titleOf = ({ run, name, item }) => name ?? item?.title ?? run;
