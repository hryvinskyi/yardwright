// @ts-check
/**
 * The language of the pages: the one the browser asks for, or one that the person chose, which a cookie tells the
 * server. A page keeps the language it was drawn in for as long as it is open, its scripts and what it reads of
 * the server alike, so a choice shows on the pages opened after it.
 */

import { cookieValue, goneCookie, lastingCookie } from './cookie-text.js';

/** @typedef {'browser' | 'en' | 'uk'} Language */
/** @typedef {ReturnType<typeof pageLanguage>} PageLanguage */

const COOKIE = 'yw_language';

/** With what a page names its language in what it asks the server for. */
const HEADER = 'Yw-Language';

/**
 * What the cookies of a page say; anything they do not name is as nobody chose it.
 * @param {string} cookies
 * @returns {Language}
 */
export function languageIn(cookies) {
  const named = cookieValue(cookies, COOKIE);
  return named === 'en' || named === 'uk' ? named : 'browser';
}

/**
 * `ask` in the language of a page, whatever was chosen since.
 * @param {typeof fetch} ask
 * @param {string} language as the page names it
 * @returns {typeof fetch}
 */
export const askingIn = (ask, language) => (input, init) => {
  const headers = new Headers(init?.headers);
  headers.set(HEADER, language);
  return ask(input, { ...init, headers });
};

/** @param {Window} win */
export function pageLanguage(win) {
  const { document: doc } = win;
  const chosen = () => languageIn(doc.cookie);
  const drawnBy = chosen();
  /** @type {Set<() => void>} */
  const listeners = new Set();
  const readAgain = () => win.location.reload();

  win.addEventListener('pageshow', (event) => {
    if (event.persisted && chosen() !== drawnBy) {
      readAgain();
    }
  });

  return {
    chosen,

    /** Whether something else was chosen after the page was drawn. */
    isChanged: () => chosen() !== drawnBy,

    /** @param {Language} language */
    choose(language) {
      doc.cookie = language === 'browser' ? goneCookie(COOKIE) : lastingCookie(COOKIE, language);
      listeners.forEach((listener) => listener());
    },

    /** Has the server draw the page in the language chosen. */
    readAgain,

    /** @param {() => void} listener told when the person chose @returns {() => void} */
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}
