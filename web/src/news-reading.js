// @ts-check
/**
 * Reading news: whoever opens the item a piece of news is about has read it. The form that marks it is
 * sent as they go, and outlives the page. When that fails the news just stays unread, with its button.
 */

/** The longest that opening an item waits for its news to be marked, in milliseconds. */
const LONGEST_WAIT_MS = 1000;

/**
 * The link a press opens, and the form that marks its news; none for a press that opens no unread news.
 * @param {Event} event
 * @returns {{ link: HTMLAnchorElement, form: HTMLFormElement } | null}
 */
function openedBy(event) {
  const link = event.target instanceof Element ? event.target.closest('[data-unread-news] .row__t') : null;
  const form = link?.closest('[data-unread-news]')?.querySelector('form') ?? null;
  return link instanceof HTMLAnchorElement && form !== null ? { link, form } : null;
}

/** Whether a press opens the link in this tab, and not in one beside. @param {MouseEvent} event */
const opensHere = (event) => event.button === 0 && !event.ctrlKey && !event.metaKey && !event.shiftKey && !event.altKey;

/**
 * Marks news as read when its item is opened, here or in a tab beside. Opened here, the item waits a
 * moment for that, so that the page of the item counts what is left.
 * @param {HTMLElement} app the `.app` element
 * @param {object} deps
 * @param {typeof fetch} [deps.send]
 * @param {(address: string) => void} deps.open goes to an address in this tab
 * @param {() => void} deps.onRead told of news that was marked
 * @param {() => void} deps.onForm told of a button of the page that marks news, or the conversations of a
 *   list, and brings a new page
 * @returns {void}
 */
export function mountNewsReading(app, { send = fetch, open, onRead, onForm }) {
  /** @param {MouseEvent} event */
  const onOpen = (event) => {
    const opened = event.button > 1 || event.defaultPrevented ? null : openedBy(event);
    if (opened === null) {
      return;
    }
    const { link, form } = opened;
    const fields = Array.from(new FormData(form)).flatMap(([name, value]) => (typeof value === 'string' ? [[name, value]] : []));
    const marked = send(form.action, {
      method: 'POST',
      body: new URLSearchParams(fields),
      credentials: 'same-origin',
      keepalive: true,
      redirect: 'manual',
    }).then(onRead, () => {});
    if (opensHere(event)) {
      event.preventDefault();
      const waited = new Promise((resolve) => { setTimeout(resolve, LONGEST_WAIT_MS); });
      Promise.race([marked, waited]).then(() => open(link.href));
    }
  };
  app.addEventListener('click', onOpen);
  app.addEventListener('auxclick', onOpen);
  app.addEventListener('submit', (event) => {
    if (event.target instanceof HTMLFormElement && event.target.matches('[data-marks-read]')) {
      onForm();
    }
  });
}
