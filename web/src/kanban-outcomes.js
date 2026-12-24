// @ts-check
/**
 * How a request of the board went, read from the server's answer: what the board says once the change
 * is made, how a refusal reads, and which items a refused creation asks about.
 */

import { id as parseId, isRecord, list, record, text } from './shape.js';

/** @typedef {import('./kanban-requests.js').Ask} Ask */
/** @typedef {import('./kanban-requests.js').Similar} Similar */
/** @typedef {import('./kanban-requests.js').Subject} Subject */

/**
 * What a change of stage says: the answer names the same stage twice when the item was not where
 * the board showed it.
 * @param {string} moved
 * @returns {(subject: Subject, body: Record<string, unknown>) => string}
 */
const staged = (moved) => ({ label }, body) => (body.from === body.to
  ? `Nothing changed: somebody moved ${label} meanwhile.`
  : `${label} ${moved}`);

/**
 * What is said of the issue a change opened in the tracker, after the rest; nothing when it opened
 * none.
 * @param {unknown} issue
 * @returns {string}
 */
const issued = (issue) => {
  if (issue === undefined) {
    return '';
  }
  return isRecord(issue) ? ` Its issue is ${String(issue.ref)}.` : ' Its issue in the tracker is being opened.';
};

/**
 * What is said of the areas a claim waits for, after the rest, by who holds them.
 * @param {unknown} pending
 * @returns {string}
 */
const awaited = (pending) => {
  /** @type {Map<string, string[]>} */
  const byHolder = new Map();
  for (const { area, holder } of list(record)(pending ?? [], '$.pending')) {
    byHolder.set(String(holder), [...(byHolder.get(String(holder)) ?? []), String(area)]);
  }
  const waits = Array.from(byHolder, ([holder, areas]) => `${areas.join(' and ')} from ${holder}`);
  return waits.length === 0 ? '' : ` It waits for ${waits.join(', ')}.`;
};

/**
 * What is said of a request a machine was asked to do.
 * @param {unknown} order
 * @param {string} does
 * @returns {string}
 */
const asked = (order, does) => `${text(record(order, '$.order').host, '$.order.host')} ${does}.`;

/**
 * What the board says once a change is made.
 * @type {Readonly<{ [A in Ask]: (subject: Subject, body: Record<string, unknown>) => string }>}
 */
const SAID = Object.freeze({
  new: (_, body) => {
    const { title } = record(body.item, '$.item');
    return body.created === true
      ? `“${String(title)}” is created.${issued(body.issue)}`
      : `“${String(title)}” was there already, so nothing was created.`;
  },
  edit: () => 'Saved.',
  note: () => 'Comment added.',
  claim: ({ label }, body) => (body.order === undefined
    ? `You hold ${label}.${awaited(body.pending)}${issued(body.issue)}`
    : asked(body.order, `starts ${label}`)),
  stop: ({ label }, body) => asked(body.order, `stops the run of ${label}`),
  resume: ({ label }, body) => asked(body.order, `goes on with ${label}`),
  withdraw: () => 'The request is cleared.',
  hold: ({ label }, body) => (body.blocked_by === undefined
    ? `${label} is on hold.`
    : `${label} waits until that item is done.`),
  lift: ({ label }) => `The hold of ${label} is lifted.`,
  release: ({ label }) => `${label} is free.`,
  reorder: ({ label }, body) => (body.moved === false ? `${label} was there already.` : `${label} moved in the queue.`),
  'to-qa': staged('is in QA.'),
  'from-qa': staged('is in Working again.'),
  'to-work': staged('is in Working again.'),
  drop: ({ label }) => `${label} is dropped.`,
});

/**
 * What the board says once a change is made.
 * @param {Ask} ask
 * @param {Subject} subject
 * @param {unknown} body the server's answer
 * @returns {string}
 */
export const saidOf = (ask, subject, body) => SAID[ask](subject, isRecord(body) ? body : {});

/**
 * The item an answer to a creation names.
 * @param {unknown} body
 * @returns {number}
 */
export const createdItem = (body) => parseId(record(record(body, '$').item, '$.item').id, '$.item.id');

/** The refusal of a start whose item says something else than the person who asked read. */
export const ITEM_CHANGED = 'run_item_changed';

/**
 * The refusals the board words itself, by code; any other reads as the server words it, and so does
 * one these words do not fit.
 * @type {Readonly<Record<string, (details: Readonly<Record<string, unknown>>) => string | undefined>>}
 */
const REFUSALS = Object.freeze({
  form_expired: () => 'This page is too old to change anything. Reload it and try again.',
  similar_items_need_answers: () => 'Open items look like this one. Say how it relates to each.',
  area_held: ({ area, holder, waiting }) => (waiting === true
    ? undefined
    : `${String(holder)} holds ${String(area)}. Leave it out, or ask them to give it up.`),
  held: (details) => `${String(details.holder)} claimed it a moment ago.`,
  [ITEM_CHANGED]: () => 'Somebody changed the item after this form was opened. Read what it says now, then ask again.',
  project_moved: () => 'This project moved to another server. Here it can only be read.',
});

/**
 * How a refusal reads. An issue that was opened for the item before the refusal is named: people see
 * it in the tracker all the same.
 * @param {{ code: string, message: string, details: Readonly<Record<string, unknown>> }} refusal
 * @returns {string}
 */
export const refusalText = ({ code, message, details }) => {
  const words = Object.hasOwn(REFUSALS, code) ? REFUSALS[code]?.(details) : undefined;
  return words === undefined ? message : `${words}${issued(details.issue)}`;
};

/**
 * The open items a refused creation asks about; none for any other refusal.
 * @param {Readonly<Record<string, unknown>>} details the refusal's details
 * @returns {readonly Similar[]}
 */
export const similarIn = (details) => (details.similar === undefined
  ? []
  : list((value, path) => {
    const raw = record(value, path);
    return { id: parseId(raw.id, `${path}.id`), title: text(raw.title, `${path}.title`) };
  })(details.similar, '$.similar'));

/**
 * The items a creation is asked about after a refusal: those it was asked about before, whose answers
 * go with it again, and those the refusal names on top.
 * @param {readonly Similar[]} before
 * @param {readonly Similar[]} more
 * @returns {readonly Similar[]}
 */
export const askedAbout = (before, more) => [...before, ...more.filter(({ id }) => before.every((one) => one.id !== id))];
