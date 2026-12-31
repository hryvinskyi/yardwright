// @ts-check
/**
 * The secret of a link that lets somebody in. It stands behind the `#` of the address, which a browser
 * sends to no server.
 */

/** The secret behind the `#` of an address; `null` where none stands there. @param {string} hash */
export const secretIn = (hash) => /^#(yw_[\w-]+)$/.exec(hash)?.[1] ?? null;

/**
 * Takes the secret of the link out of the address of a page, so that it is neither in a picture of the
 * page nor where the tab goes back to. A browser may have it in its list of visited pages all the same.
 * @param {Window} view
 * @returns {string | null} `null` where the address has none, as after the page was loaded again
 */
export function takeSecret(view) {
  const { hash, pathname, search } = view.location;
  const secret = secretIn(hash);
  if (secret !== null) {
    view.history.replaceState(null, '', `${pathname}${search}`);
  }
  // A link pasted into the address of this very page changes nothing but what stands behind its `#`, and
  // loads nothing by itself.
  view.addEventListener('hashchange', () => {
    if (secretIn(view.location.hash) !== null) {
      view.location.reload();
    }
  });
  return secret;
}
