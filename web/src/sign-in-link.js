// @ts-check
/**
 * The links a page has to the sign-in page (`a[data-sign-in]`): signing in leads back to the page they
 * are pressed on. The address is written when a person presses, since a page goes on after its session
 * ended: a window closes, a filter changes.
 */

/** What opens a link, or offers to: a press, one with the middle button, and the menu of the link. */
const PRESSES = ['click', 'auxclick', 'contextmenu'];

/**
 * How long the address of a page to come back to may be, as the sign-in takes it. Encoded in a link it
 * takes up to three times as much, which still fits in what proxies allow for an address.
 */
const LONGEST = 2000;

/**
 * The address to sign in at, from where a person comes back to the page at `address`, unless that one
 * is too long to be named.
 * @param {string} login the path of the sign-in page
 * @param {string} address the page's whole address
 * @returns {string}
 */
export function signInAddress(login, address) {
  const { pathname, search, hash } = new URL(address);
  const next = `${pathname}${search}${hash}`;
  return next.length > LONGEST ? login : `${login}?${new URLSearchParams({ next })}`;
}

/**
 * Has the links to the sign-in page name the page they are pressed on, also those drawn later.
 * @param {Document} doc
 * @param {{ login: string, address: Pick<import('./readable-address.js').PageAddress, 'readable'> }} deps
 *   the path of the sign-in page, and the address the page is read from again
 * @returns {void}
 */
export function mountSignInLinks(doc, { login, address }) {
  const name = (/** @type {Event} */ event) => {
    const link = event.target instanceof Element ? event.target.closest('a[data-sign-in]') : null;
    link?.setAttribute('href', signInAddress(login, address.readable()));
  };
  PRESSES.forEach((press) => doc.addEventListener(press, name, { capture: true }));
}
