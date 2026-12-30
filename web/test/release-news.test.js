import assert from 'node:assert/strict';
import { test } from 'node:test';

import { releaseNews } from '../src/release-news.js';

/** A browser that keeps `last` as the release that was read of. @param {string | null} last */
function browserThatRead(last) {
  let kept = last;
  const localStorage = { getItem: () => kept, setItem: (/** @type {string} */ _name, /** @type {string} */ text) => { kept = text; } };
  const win = /** @type {Window} */ (/** @type {unknown} */ ({ localStorage, addEventListener: () => {} }));
  return { win, kept: () => kept };
}

test('only a release after the one that was read of is new, and a browser that never read of one starts from this one', () => {
  const cases = /** @type {const} */ ([
    ['0.9.1', '0.10.0', true],
    ['0.9.1', '1.0.0', true],
    ['0.9.1', '0.9.1', false],
    ['0.10.0-rc.1', '0.10.0', false],
    ['0.10.0', '0.9.9', false],
    [null, '0.10.0', false],
    ['nonsense', '0.10.0', false],
  ]);
  for (const [last, release, isNew] of cases) {
    const { win } = browserThatRead(last);
    assert.equal(releaseNews(win, release).isNew(), isNew, `${last} then ${release}`);
  }
});

test('a server that goes back to an older release does not make the newer one unread', () => {
  const { win, kept } = browserThatRead('0.10.0');
  releaseNews(win, '0.9.1').seen();
  assert.equal(kept(), '0.10.0');
  const news = releaseNews(win, '0.11.0');
  news.seen();
  assert.equal(news.isNew(), false);
  assert.equal(kept(), '0.11.0');
});
