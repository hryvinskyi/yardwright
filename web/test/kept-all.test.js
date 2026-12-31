// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { browserKept } from '../src/kept-all.js';

/** What a browser keeps by name. @param {Record<string, string>} texts @returns {Storage} */
function keeping(texts) {
  const kept = new Map(Object.entries(texts));
  return {
    get length() { return kept.size; },
    key: (at) => [...kept.keys()][at] ?? null,
    getItem: (name) => kept.get(name) ?? null,
    setItem: (name, text) => { kept.set(name, text); },
    removeItem: (name) => { kept.delete(name); },
    clear: () => kept.clear(),
  };
}

/** A browser with these stores, or one that refuses them. @param {{ local: Storage, session: Storage } | null} stores */
function browser(stores) {
  const store = (/** @type {'local' | 'session'} */ name) => () => {
    if (stores === null) {
      throw new DOMException('Refused.', 'SecurityError');
    }
    return stores[name];
  };
  const win = Object.defineProperties(Object.assign(new EventTarget(), { StorageEvent: Event }), {
    localStorage: { get: store('local') },
    sessionStorage: { get: store('session') },
  });
  const nothing = { look: { choose() {}, foldRail() {} }, language: { choose() {} }, alerts: { forget() {} } };
  return browserKept(/** @type {Window & typeof globalThis} */ (/** @type {unknown} */ (win)), nothing);
}

/** @param {Storage} store */
const names = (store) => Array.from({ length: store.length }, (_, at) => store.key(at));

test('all that yw keeps is forgotten, for whoever it is, and nothing of another program', () => {
  const local = keeping({ 'yw.editor': 'zed', 'wiki.theme': 'dark', 'yw.not-known-here': '1' });
  const session = keeping({ 'yw.draft.note:1 7:3': '{}', 'yw.remarks.r-1 7:4': '{}', ywish: '1' });
  browser({ local, session }).forget();
  assert.deepEqual([names(local), names(session)], [['wiki.theme'], ['ywish']]);
});

test('only what somebody typed counts as not sent', () => {
  const unsent = (/** @type {string} */ name) => browser({ local: keeping({}), session: keeping({ [name]: '1' }) }).hasUnsent();
  assert.deepEqual(['yw.alert-sound', 'yw.draft.note:1 7:3', 'yw.remarks.r-1 7:3'].map(unsent), [false, true, true]);
});

test('in a browser that keeps nothing for a page there is nothing to forget', () => {
  const kept = browser(null);
  assert.equal(kept.hasUnsent(), false);
  assert.doesNotThrow(() => kept.forget());
});
