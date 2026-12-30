// @ts-check
/**
 * What a person has read of the releases of yw in this browser. A browser that was never here before knows
 * the release it met first, so nobody new is told what is new.
 */

import { keptText } from './kept-choice.js';

/**
 * @typedef {object} ReleaseNews
 * @property {string} release the release of yw the server is
 * @property {() => boolean} isNew whether it is newer than the one the person read of last
 * @property {() => void} seen the person read of it, or does not want to
 * @property {(listener: () => void) => () => void} subscribe tells when they did, in another tab too
 */

/** The three numbers of a release; `null` for a text that names none. @param {string} text */
const numbersOf = (text) => /^(\d+)\.(\d+)\.(\d+)/.exec(text)?.slice(1).map(Number) ?? null;

/**
 * Whether one release came after another. Those tried before a release count as the release.
 * @param {readonly number[]} release
 * @param {readonly number[]} other
 */
function isAfter(release, other) {
  const at = release.findIndex((number, place) => number !== other[place]);
  return at !== -1 && (release[at] ?? 0) > (other[at] ?? 0);
}

/**
 * @param {Window} win
 * @param {string} release the release of yw the server is
 * @returns {ReleaseNews}
 */
export function releaseNews(win, release) {
  const { read, keep, subscribe } = keptText(win, 'yw.release-read');
  const now = numbersOf(release);
  const readOf = () => numbersOf(read() ?? '');
  const isNew = () => {
    const last = readOf();
    return now !== null && last !== null && isAfter(now, last);
  };
  if (now !== null && readOf() === null) {
    keep(release);
  }
  return {
    release,
    isNew,
    seen: () => {
      if (isNew()) {
        keep(release);
      }
    },
    subscribe,
  };
}

/**
 * Shows the strip of Now that tells of a newer release while there is one to tell of, and takes the page
 * of the releases for read.
 * @param {HTMLElement} app the `.app` element
 * @param {ReleaseNews} news
 * @returns {void}
 */
export function mountReleaseNews(app, news) {
  if (app.dataset.screen === 'releases') {
    news.seen();
    return;
  }
  const strip = app.querySelector('[data-release-news]');
  if (!(strip instanceof HTMLElement)) {
    return;
  }
  const show = () => {
    strip.hidden = !news.isNew();
  };
  strip.querySelector('[data-release-seen]')?.addEventListener('click', () => {
    news.seen();
    strip.hidden = true;
    const heading = app.querySelector('h1');
    if (heading instanceof HTMLElement) {
      heading.focus();
    }
  });
  news.subscribe(show);
  show();
}
