// @ts-check
/**
 * How the person wants the pages drawn: in light or dark colours or as the system says, and with the
 * rail whole or folded to a strip. The cookies the server draws the next page from hold it, and every
 * open tab of the browser follows them: one that changed them tells the others, which read them again,
 * as a page does that the browser shows again from its memory.
 */

import { cookieValue, goneCookie, lastingCookie } from './cookie-text.js';

/** @typedef {'system' | 'light' | 'dark'} Theme */
/** @typedef {{ theme: Theme, isRailFolded: boolean }} Look */
/** @typedef {ReturnType<typeof pageLook>} PageLook */

const THEME_COOKIE = 'yw_theme';
const RAIL_COOKIE = 'yw_rail';

/** Where the tabs tell each other that it changed. */
const CHANNEL = 'yw.look';

/**
 * What the cookies of a page say; anything they do not name is as nobody chose it.
 * @param {string} cookies
 * @returns {Look}
 */
export function lookIn(cookies) {
  const theme = cookieValue(cookies, THEME_COOKIE);
  return {
    theme: theme === 'light' || theme === 'dark' ? theme : 'system',
    isRailFolded: cookieValue(cookies, RAIL_COOKIE) === 'folded',
  };
}

/** @param {Window & typeof globalThis} win */
export function pageLook(win) {
  const { document: doc } = win;
  const root = doc.documentElement;
  const system = win.matchMedia('(prefers-color-scheme: dark)');
  const tabs = new win.BroadcastChannel(CHANNEL);
  /** @type {Set<() => void>} */
  const listeners = new Set();
  let look = lookIn(doc.cookie);

  const tell = () => listeners.forEach((listener) => listener());
  const follow = () => {
    look = lookIn(doc.cookie);
    const { theme, isRailFolded } = look;
    root.toggleAttribute('data-theme', theme !== 'system');
    root.toggleAttribute('data-rail', isRailFolded);
    if (theme !== 'system') {
      root.setAttribute('data-theme', theme);
    }
    if (isRailFolded) {
      root.setAttribute('data-rail', 'folded');
    }
    doc.querySelector('meta[name="color-scheme"]')?.setAttribute('content', theme === 'system' ? 'light dark' : theme);
    tell();
  };
  /** @param {string} cookie */
  const keep = (cookie) => {
    doc.cookie = cookie;
    follow();
    tabs.postMessage('changed');
  };

  tabs.addEventListener('message', follow);
  system.addEventListener('change', tell);
  win.addEventListener('pageshow', (event) => {
    if (event.persisted) {
      follow();
    }
  });

  return {
    /** @returns {Look} */
    chosen: () => look,

    /** Whether the page is drawn in dark colours now, whoever decided it. */
    isDark: () => (look.theme === 'system' ? system.matches : look.theme === 'dark'),

    /** @param {Theme} theme */
    choose: (theme) => keep(theme === 'system' ? goneCookie(THEME_COOKIE) : lastingCookie(THEME_COOKIE, theme)),

    /** @param {boolean} isFolded */
    foldRail: (isFolded) => keep(isFolded ? lastingCookie(RAIL_COOKIE, 'folded') : goneCookie(RAIL_COOKIE)),

    /** @param {() => void} listener told when it changed, by the system too @returns {() => void} */
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}
