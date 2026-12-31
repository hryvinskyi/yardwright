// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { askingIn, languageIn, pageLanguage } from '../src/page-language.js';

/** A page whose cookies are `cookie`, with what it was asked to read again. @param {string} cookie */
function page(cookie) {
  let reads = 0;
  const win = Object.assign(new EventTarget(), {
    document: { cookie },
    location: { reload: () => { reads += 1; } },
  });
  const language = pageLanguage(/** @type {Window} */ (/** @type {unknown} */ (win)));
  const shownAgain = (/** @type {boolean} */ persisted) => win.dispatchEvent(Object.assign(new Event('pageshow'), { persisted }));
  return { win, language, shownAgain, reads: () => reads };
}

test('a cookie names only a language that the pages have', () => {
  assert.deepEqual(['yw_language=uk', 'yw_language=en', 'yw_language=de', ''].map(languageIn), ['uk', 'en', 'browser', 'browser']);
});

test('a page that the browser shows from its memory is read again once another language was chosen, and only then', () => {
  const { win, shownAgain, reads } = page('yw_language=en');
  shownAgain(true);
  assert.equal(reads(), 0);
  win.document.cookie = 'yw_language=uk';
  shownAgain(false);
  assert.equal(reads(), 0);
  shownAgain(true);
  assert.equal(reads(), 1);
});

test('what a page asks for is asked in its own language, with all else as it was', async () => {
  /** @type {RequestInit | undefined} */
  let sent;
  const ask = askingIn(async (_input, init) => {
    sent = init;
    return new Response();
  }, 'uk');
  await ask('/ui/claims', { method: 'POST', headers: { 'X-CSRF-Token': 't' } });
  assert.equal(sent?.method, 'POST');
  assert.deepEqual(Object.fromEntries(new Headers(sent?.headers)), { 'x-csrf-token': 't', 'yw-language': 'uk' });
});
