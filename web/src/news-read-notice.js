// @ts-check
/**
 * Tells the open tabs of the browser that news was read, so that each counts it again: no event of
 * the project says so. When it was read is kept where every tab finds it, so a tab whose page was
 * asked for before that learns of it as well. Without the browser's storage nothing is told, and a
 * tab counts again with its next page.
 */

/** When news was read last, for every tab. */
const READ_AT = 'yw.news-read';

/** That a form of this tab is marking news, for the page that answers it. */
const MARKING = 'yw.news-marking';

/**
 * What `use` answers; nothing in a browser that keeps nothing for a page.
 * @template T
 * @param {() => T} use
 * @returns {T | null}
 */
function whereKept(use) {
  try {
    return use();
  } catch {
    return null;
  }
}

/**
 * @param {Window} win
 * @param {() => void} refresh reads the counts of this page again
 */
export function newsReadNotice(win, refresh) {
  const tell = () => {
    whereKept(() => win.localStorage.setItem(READ_AT, String(Date.now())));
  };

  win.addEventListener('storage', (event) => {
    if (event.key === READ_AT) {
      refresh();
    }
  });
  if (Number(whereKept(() => win.localStorage.getItem(READ_AT))) > win.performance.timeOrigin) {
    refresh();
  }
  if (whereKept(() => win.sessionStorage.getItem(MARKING)) !== null) {
    whereKept(() => win.sessionStorage.removeItem(MARKING));
    tell();
  }

  return {
    /** News was marked as read. */
    tell,

    /** A form that marks news was sent, and its answer is a page of its own. */
    tellFromNextPage: () => {
      whereKept(() => win.sessionStorage.setItem(MARKING, 'sent'));
    },
  };
}
