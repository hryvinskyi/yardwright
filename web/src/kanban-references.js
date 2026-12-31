// @ts-check
/**
 * The things the board's answers name — a ticket, a person, an area, a pull request, a text with
 * the references in it — parsed into what the board draws. An address is only ever a path of this
 * service or a web address: anything else breaks the contract and never becomes a link.
 */

import { ContractError, count, flag, id, instant, list, nullable, record, text } from './shape.js';
import { isLocalPath } from './view-config.js';

/**
 * Where a name leads: in this service, or outside it in a new tab.
 * @typedef {{ href: string, outside: boolean }} Link
 */

/**
 * A ticket or a pull request: its short name, its full one, and where each leads. `out` is the page
 * outside this service beside a name that leads to a page of this service.
 * @typedef {{ label: string, title: string, main: Link, out: { href: string, name: string } | null }} Named
 */

/** @typedef {{ handle: string, initials: string, colour: number, href: string }} Person */

/** @typedef {{ label: string, full: string, href: string }} Area */

/** @typedef {readonly { text: string, link: Link | null }[]} LinkedText */

/**
 * A hold of an item: what it waits for, and what its writer said.
 * @typedef {object} Hold
 * @property {number} id
 * @property {boolean} needsPerson whether it waits for a person, who alone lifts it
 * @property {string} label the kind of wait, in words
 * @property {Named | null} item the item it waits for
 * @property {string | null} detail
 * @property {LinkedText} text
 * @property {Date} set
 */

/** @type {import('./shape.js').Parse<Link>} */
export const link = (value, path) => {
  const raw = record(value, path);
  const href = text(raw.href, `${path}.href`);
  const outside = flag(raw.outside, `${path}.outside`);
  if (outside ? !/^https?:\/\//i.test(href) : !isLocalPath(href)) {
    throw new ContractError(`${path}.href`, outside ? 'a web address' : 'a path of this service');
  }
  return { href, outside };
};

/** @type {import('./shape.js').Parse<string>} */
export const localPath = (value, path) => {
  const href = text(value, path);
  if (!isLocalPath(href)) {
    throw new ContractError(path, 'a path of this service');
  }
  return href;
};

/** @type {import('./shape.js').Parse<Date>} */
export const moment = (value, path) => instant(record(value, path).iso, `${path}.iso`);

/**
 * Whether an item is named by a reference, such as an issue of a tracker; one that is not is named by
 * its id.
 * @param {Named} ticket
 * @returns {boolean}
 */
export const isReferenced = ({ title }) => !title.startsWith('#');

/** @type {import('./shape.js').Parse<Named>} */
export const ticket = (value, path) => {
  const raw = record(value, path);
  const out = nullable(link)(raw.out, `${path}.out`);
  return {
    label: text(raw.label, `${path}.label`),
    title: text(raw.title, `${path}.title`),
    main: link(raw.main, `${path}.main`),
    out: out === null ? null : { href: out.href, name: text(raw.out_name, `${path}.out_name`) },
  };
};

/** How many subtasks of an item are done. @type {import('./shape.js').Parse<{ done: number, of: number }>} */
export const subtaskCount = (value, path) => {
  const raw = record(value, path);
  return { done: count(raw.done, `${path}.done`), of: count(raw.of, `${path}.of`) };
};

/** @type {import('./shape.js').Parse<Named>} */
export const pullRequest = (value, path) => {
  const raw = record(value, path);
  const out = nullable(record)(raw.out, `${path}.out`);
  return {
    label: text(raw.label, `${path}.label`),
    title: text(raw.title, `${path}.title`),
    main: link(raw.main, `${path}.main`),
    out: out === null
      ? null
      : { href: link(out.link, `${path}.out.link`).href, name: text(out.name, `${path}.out.name`) },
  };
};

/** @type {import('./shape.js').Parse<Named>} */
export const branch = (value, path) => {
  const raw = record(value, path);
  const label = text(raw.label, `${path}.label`);
  return { label, title: label, main: link(raw.main, `${path}.main`), out: null };
};

/** @type {import('./shape.js').Parse<Person>} */
export const person = (value, path) => {
  const raw = record(value, path);
  return {
    handle: text(raw.handle, `${path}.handle`),
    initials: text(raw.initials, `${path}.initials`),
    colour: count(raw.colour, `${path}.colour`),
    href: localPath(raw.href, `${path}.href`),
  };
};

/** @type {import('./shape.js').Parse<Area>} */
export const area = (value, path) => {
  const raw = record(value, path);
  return {
    label: text(raw.label, `${path}.label`),
    full: text(raw.full, `${path}.full`),
    href: localPath(raw.href, `${path}.href`),
  };
};

/** @type {import('./shape.js').Parse<LinkedText>} */
export const linkedText = (value, path) =>
  list((piece, at) => {
    const raw = record(piece, at);
    return { text: text(raw.text, `${at}.text`), link: nullable(link)(raw.link, `${at}.link`) };
  })(record(value, path).pieces, `${path}.pieces`);

/** @type {import('./shape.js').Parse<Hold>} */
export const hold = (value, path) => {
  const raw = record(value, path);
  const wait = record(raw.wait, `${path}.wait`);
  return {
    id: id(raw.id, `${path}.id`),
    needsPerson: flag(raw.needs_person, `${path}.needs_person`),
    label: text(wait.label, `${path}.wait.label`),
    item: nullable(ticket)(wait.item, `${path}.wait.item`),
    detail: nullable(text)(wait.detail, `${path}.wait.detail`),
    text: linkedText(raw.text, `${path}.text`),
    set: moment(raw.set, `${path}.set`),
  };
};

/**
 * A linked text without its links.
 * @param {LinkedText} linked
 * @returns {string}
 */
export const plain = (linked) => linked.map((piece) => piece.text).join('');
