// @ts-check
/**
 * Where the files chosen in a form go: how many it takes and which, how one of them is sent and taken
 * back, and the field the form names them in. A form that is not listed here takes no files. Pure, so
 * nothing else on the page asks which form it has before it.
 */

import { MOST_ON_NOTE, MOST_WITH_WORDS, flawOf, flawOfPicture } from './kanban-attaching.js';
import { id as parseId, record, text } from './shape.js';

/** @typedef {import('./kanban-requests.js').Ask} Ask */
/** @typedef {import('./kanban-attaching.js').Chosen} Chosen */

/**
 * A place on the server that files are sent to.
 * @typedef {object} Way
 * @property {(file: Pick<Chosen, 'key' | 'name'>) => import('./kanban-gateway.js').Upload} upload the request that
 *   carries one: the same again for the same file, so that it is kept once
 * @property {(body: unknown) => string} storedAs the name the server knows a file by, from its answer
 */

/**
 * The way of files that go before their form, which then names them.
 * @typedef {Way & {
 *   field: string,
 *   takeBack: (file: string) => import('./kanban-gateway.js').Change,
 * }} WayAhead
 */

/** The item a form is about, and what was picked with it. @typedef {{ item: number | null, pick: string }} About */

/**
 * The files of a form.
 * @typedef {object} FormFiles
 * @property {number} most how many it takes
 * @property {(picked: import('./kanban-attaching.js').Picked) => string | null} flaw why one cannot go
 * @property {(about: About) => WayAhead | null} ahead `null` where they go to what the form makes, once it is made
 */

/**
 * The way of the files of an item. Those that are to go with a comment are a `draft` until it is written.
 * @param {number} item
 * @param {boolean} draft
 * @returns {Way}
 */
const toItem = (item, draft) => ({
  upload: ({ key, name }) => ({
    method: 'POST',
    path: `/items/${item}/files?${new URLSearchParams({ name, key, ...(draft ? { draft: 'true' } : {}) })}`,
  }),
  storedAs: (body) => String(parseId(record(record(body, '$').file, '$.file').id, '$.file.id')),
});

/** The way of the files an item itself gets. @param {number} item */
export const ownWay = (item) => toItem(item, false);

/**
 * The way of the pictures for the agent of a run.
 * @param {string} run
 * @returns {WayAhead}
 */
function toWords(run) {
  const at = (/** @type {string} */ key) => `/runs/${encodeURIComponent(run)}/words/pictures/${encodeURIComponent(key)}`;
  return {
    upload: ({ key, name }) => ({ method: 'PUT', path: `${at(key)}?${new URLSearchParams({ name })}` }),
    storedAs: (body) => text(record(record(body, '$').picture, '$.picture').key, '$.picture.key'),
    field: 'picture',
    takeBack: (key) => ({ method: 'DELETE', path: at(key) }),
  };
}

/** @type {Readonly<Partial<Record<Ask, FormFiles>>>} */
const FILES_OF = Object.freeze({
  new: { most: Infinity, flaw: flawOf, ahead: () => null },
  note: {
    most: MOST_ON_NOTE,
    flaw: flawOf,
    ahead: ({ item }) => (item === null ? null : {
      ...toItem(item, true),
      field: 'file',
      takeBack: (file) => ({ method: 'DELETE', path: `/items/${item}/files/${file}?draft=true` }),
    }),
  },
  tell: { most: MOST_WITH_WORDS, flaw: flawOfPicture, ahead: ({ pick }) => toWords(pick) },
});

/** What is known of the files of a form; `null` for one that takes none. @param {Ask} ask @returns {FormFiles | null} */
export const filesOf = (ask) => FILES_OF[ask] ?? null;
