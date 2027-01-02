/** A board over a server whose answers a test gives, for the tests of what the board shows. */

import { filledWith } from '../src/kanban-filled.js';
import { createKanban } from '../src/kanban-store.js';
import { board } from './kanban-sample.js';

/** @template T @typedef {import('../src/kanban-gateway.js').ReadOutcome<T>} ReadOutcome */
/** @typedef {import('../src/kanban-gateway.js').ChangeOutcome} ChangeOutcome */

/**
 * A file as the server is sent it: one of an item, or a picture for the words to a run.
 * @typedef {{ item?: number, draft?: boolean, run?: string, name: string, key: string }} SentFile
 */

/** @param {import('../src/kanban-gateway.js').Upload} to @returns {SentFile} */
function fileSent({ path }) {
  const { pathname, searchParams } = new URL(path, 'https://yw.example.com');
  const [, kind, of = '', ...rest] = pathname.split('/');
  const name = searchParams.get('name') ?? '';
  return kind === 'runs'
    ? { run: of, name, key: rest.at(-1) ?? '' }
    : { item: Number(of), name, key: searchParams.get('key') ?? '', draft: searchParams.get('draft') === 'true' };
}

/**
 * The answer to a file the server took: that of an item it numbers by its key, a picture for words keeps its key.
 * @param {SentFile} to
 * @returns {ChangeOutcome}
 */
export const stored = ({ run, key, name }) => ({
  kind: 'ok',
  body: run === undefined
    ? { file: { id: 100 + Number(key) }, existing: false }
    : { picture: { key, name, kind: 'png', size: 1 } },
});

/** Lets every settled promise run its handlers. */
export const settle = () => new Promise((resolve) => setImmediate(resolve));

export const NOTHING = filledWith([]);

/** What a tab keeps. @returns {import('../src/tab-keep.js').Store & import('../src/tab-keep.js').Texts} */
export function tab() {
  /** @type {Map<string, string>} */
  const kept = new Map();
  return {
    get length() {
      return kept.size;
    },
    key: (at) => [...kept.keys()][at] ?? null,
    names: () => [...kept.keys()],
    getItem: (name) => kept.get(name) ?? null,
    setItem: (name, text) => {
      kept.set(name, text);
    },
    removeItem: (name) => {
      kept.delete(name);
    },
  };
}

/**
 * A board over a server whose answers the test gives, one read at a time, and an address bar.
 * @param {{
 *   href?: string,
 *   change?: ChangeOutcome | Promise<ChangeOutcome> | (() => ChangeOutcome | Promise<ChangeOutcome>),
 *   upload?: (to: SentFile) => ChangeOutcome | Promise<ChangeOutcome>,
 *   storage?: () => import('../src/tab-keep.js').Texts,
 *   keysAfter?: number,
 *   opensFiles?: () => boolean,
 *   hiddenColumns?: () => import('../src/kanban-hidden-columns.js').Hidden,
 *   hiddenParts?: () => import('../src/kanban-hidden-parts.js').Hidden,
 * }} [given] `change` is how the server answers every change, at once or later, `upload` how it answers
 *   a file, `storage` where the tab keeps things, `keysAfter` the number its keys go on from,
 *   `opensFiles` whether the person opens files in an editor, `hiddenColumns` those they keep off the board, and `hiddenParts`
 *   what of the cards they do without
 */
export function harness({ href = 'https://yw.example.com/ui/kanban', change = { kind: 'ok', body: {} }, upload = stored, storage = () => tab(), keysAfter = 0, opensFiles = () => false, hiddenColumns = () => new Set(), hiddenParts = () => new Set() } = {}) {
  /** @type {((answer: ReadOutcome<import('../src/kanban-cards.js').Board>) => void)[]} */
  const boards = [];
  /** @type {{ id: number, answer: (answer: ReadOutcome<import('../src/kanban-item.js').Item>) => void }[]} */
  const items = [];
  /** @type {import('../src/kanban-gateway.js').Change[]} */
  const sent = [];
  /** The files sent, in order. @type {SentFile[]} */
  const uploaded = [];
  let keys = keysAfter;
  /** The runs whose steps were asked for, with the session and the helper. @type {string[]} */
  const read = [];
  /** @type {((answer: ReadOutcome<import('../src/kanban-steps.js').StepPage>) => void)[]} */
  const steps = [];
  /** The runs whose changes were asked for, each with its answer. @type {{ run: string, answer: (answer: ReadOutcome<import('../src/kanban-changes.js').Changes | null>) => void }[]} */
  const changes = [];
  /** The runs whose reviewers were asked about, each with its answer. @type {{ run: string, answer: (answer: ReadOutcome<import('../src/kanban-reviewers.js').Reviewers>) => void }[]} */
  const reviewers = [];
  /** What the next reads of the machines find, at once or later; the last answer stands. @type {(ReadOutcome<import('../src/kanban-control.js').Control> | Promise<ReadOutcome<import('../src/kanban-control.js').Control>>)[]} */
  const controls = [{ kind: 'ok', value: { machines: [], orders: [] } }];
  const reads = { control: 0 };
  /** What the board is to do later, none of it done by itself. @type {{ run: () => void, ms: number }[]} */
  const timers = [];
  /** The address, and how many steps the browser can go back from it. */
  const bar = { href, steps: 0 };
  const go = (/** @type {string} */ path) => {
    bar.href = new URL(path, bar.href).href;
  };
  const push = (/** @type {string} */ path) => {
    go(path);
    bar.steps += 1;
  };
  let signedOut = 0;
  /** Whether each read of the board shown came, as the page was told. @type {boolean[]} */
  const told = [];
  const kanban = createKanban({
    gateway: {
      board: () => new Promise((resolve) => boards.push(resolve)),
      item: (id) => new Promise((resolve) => items.push({ id, answer: resolve })),
      steps: ({ run, session, helper }) => {
        read.push([run, ...(session === undefined ? [] : [`session ${session}`]), ...(helper === null ? [] : [helper])].join(' '));
        return new Promise((resolve) => steps.push(resolve));
      },
      changes: (run) => new Promise((resolve) => changes.push({ run, answer: resolve })),
      reviewers: (run) => new Promise((resolve) => reviewers.push({ run, answer: resolve })),
      impact: async () => ({ kind: 'failed' }),
      control: async () => {
        reads.control += 1;
        const answer = controls.length > 1 ? controls.shift() : controls[0];
        return answer ?? { kind: 'failed' };
      },
      answer: () => new Promise(() => {}),
      setup: () => new Promise(() => {}),
      sealed: () => new Promise(() => {}),
      ending: () => new Promise(() => {}),
      candidates: () => new Promise(() => {}),
      published: async () => ({ kind: 'failed' }),
      files: () => new Promise(() => {}),
      starts: () => new Promise(() => {}),
      send: async (one) => {
        sent.push(one);
        return typeof change === 'function' ? change() : change;
      },
      upload: async (to) => {
        const file = fileSent(to);
        uploaded.push(file);
        return upload(file);
      },
      savedTexts: async () => ({ kind: 'failed' }),
      mail: async () => ({ kind: 'failed' }),
      labels: async () => ({ kind: 'failed' }),
      runs: async () => ({ kind: 'failed' }),
      text: async () => ({ kind: 'failed' }),
    },
    address: { href: () => bar.href, push, replace: go },
    timer: { set: (run, ms) => timers.push({ run, ms }), clear: () => {} },
    hidden: () => false,
    opensFiles,
    hiddenColumns,
    hiddenParts,
    newKey: () => {
      keys += 1;
      return String(keys);
    },
    storage,
    now: () => new Date(2026, 2, 1, 10, 1, 5),
    onRead: (isRead) => told.push(isRead),
    onSignedOut: () => {
      signedOut += 1;
    },
  });
  return { kanban, boards, items, sent, uploaded, read, steps, changes, reviewers, controls, reads, timers, bar, told, signedOut: () => signedOut };
}

/**
 * @param {readonly import('../src/kanban-cards.js').Card[]} cards
 * @returns {ReadOutcome<import('../src/kanban-cards.js').Board>}
 */
export const shown = (cards) => ({ kind: 'ok', value: board(cards) });

/** A board that shows the cards given. @param {readonly import('../src/kanban-cards.js').Card[]} cards @param {Parameters<typeof harness>[0]} [given] */
export async function showing(cards, given) {
  const all = harness(given);
  const read = all.kanban.refresh();
  all.boards.shift()?.(shown(cards));
  await read;
  return all;
}
