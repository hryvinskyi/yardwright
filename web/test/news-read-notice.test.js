import assert from 'node:assert/strict';
import { test } from 'node:test';

import { newsReadNotice } from '../src/news-read-notice.js';

/** The tabs of one browser: what one of them keeps for all is told to the others. */
function tabs() {
  /** @type {Map<string, string>} */
  const shared = new Map();
  /** @type {Set<{ hear: (event: object) => void }>} */
  const open = new Set();
  /**
   * A page of a tab, asked for at the moment `askedAt`.
   * @param {number} askedAt
   * @param {Map<string, string>} own what the tab keeps for its next pages
   */
  const page = (askedAt, own = new Map()) => {
    const tab = { hear: (/** @type {object} */ _event) => {} };
    /** @param {Map<string, string>} kept @param {(key: string) => void} [told] */
    const storage = (kept, told = () => {}) => ({
      getItem: (/** @type {string} */ key) => kept.get(key) ?? null,
      setItem: (/** @type {string} */ key, /** @type {string} */ value) => { kept.set(key, value); told(key); },
      removeItem: (/** @type {string} */ key) => { kept.delete(key); },
    });
    const win = {
      localStorage: storage(shared, (key) => open.forEach((other) => other !== tab && other.hear({ key }))),
      sessionStorage: storage(own),
      performance: { timeOrigin: askedAt },
      addEventListener: (/** @type {string} */ type, /** @type {(event: object) => void} */ listener) => {
        assert.equal(type, 'storage');
        tab.hear = listener;
      },
    };
    let refreshed = 0;
    const notice = newsReadNotice(/** @type {Window} */ (/** @type {unknown} */ (win)), () => { refreshed += 1; });
    open.add(tab);
    return { ...notice, own, hear: (/** @type {string} */ key) => tab.hear({ key }), refreshed: () => refreshed };
  };
  return page;
}

test('every other open tab counts again when news was read, and for nothing else that is kept', () => {
  const page = tabs();
  const [here, beside] = [page(Date.now()), page(Date.now())];
  here.tell();
  assert.deepEqual([here.refreshed(), beside.refreshed()], [0, 1]);
  beside.hear('another-key');
  assert.equal(beside.refreshed(), 1);
});

test('a page asked for before the news was marked counts again, and one asked for after does not', () => {
  const page = tabs();
  page(Date.now()).tell();
  assert.equal(page(Date.now() - 1000).refreshed(), 1);
  assert.equal(page(Date.now() + 1000).refreshed(), 0);
});

test('news marked by a form of the page is told by the page that answers it, once', () => {
  const page = tabs();
  const [here, beside] = [page(Date.now()), page(Date.now())];
  here.tellFromNextPage();
  assert.equal(beside.refreshed(), 0);
  page(Date.now(), here.own);
  assert.equal(beside.refreshed(), 1);
  page(Date.now(), here.own);
  assert.equal(beside.refreshed(), 1);
});
