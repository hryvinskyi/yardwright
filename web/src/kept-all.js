// @ts-check
/**
 * All that this browser keeps for the pages of yw, whoever it keeps it for, and forgetting it at once.
 * The name of whatever a page keeps begins with `yw.`, so nothing new has to be listed here, and what
 * other pages of the same address keep is left alone. The colours, the rail and the language stand in
 * cookies, as the server draws the pages by them. The cookie of the sign-in is out of a script's reach, and stays.
 */

import { DRAFTS } from './kanban-drafts.js';
import { REMARKS } from './kanban-remark-box.js';

const OURS = 'yw.';

/** @typedef {ReturnType<typeof browserKept>} BrowserKept */

/**
 * The names of what a page of yw keeps there; none in a browser that keeps nothing for a page.
 * @param {() => Storage} open
 */
const namesIn = (open) => {
  try {
    const store = open();
    return Array.from({ length: store.length }, (_, at) => store.key(at) ?? '').filter((name) => name.startsWith(OURS));
  } catch {
    return [];
  }
};

/**
 * @param {Window & typeof globalThis} win
 * @param {object} chosen what holds a choice of its own beside what is kept
 * @param {Pick<import('./look.js').PageLook, 'choose' | 'foldRail'>} chosen.look
 * @param {Pick<import('./page-language.js').PageLanguage, 'choose'>} chosen.language
 * @param {Pick<import('./browser-alerts.js').BrowserAlerts, 'forget'>} chosen.alerts
 */
export function browserKept(win, { look, language, alerts }) {
  const stores = [() => win.localStorage, () => win.sessionStorage];
  return {
    /** Whether something was typed in this tab that nobody sent. */
    hasUnsent: () => namesIn(() => win.sessionStorage).some((name) => name.startsWith(DRAFTS) || name.startsWith(REMARKS)),

    /** Forgets all of it. The other tabs hear of it from the browser, and this one is told as they are. */
    forget() {
      look.choose('system');
      look.foldRail(false);
      language.choose('browser');
      alerts.forget();
      stores.forEach((open) => namesIn(open).forEach((name) => open().removeItem(name)));
      win.dispatchEvent(new win.StorageEvent('storage', { key: null }));
    },
  };
}
