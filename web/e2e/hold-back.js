// @ts-check
/**
 * Keeping a request of a page on its way for as long as a case needs, so that the case can act before
 * the answer comes.
 */

/**
 * Holds back what the page sends to `address` from now on.
 * @param {import('@playwright/test').Page} page
 * @param {string} address a glob
 * @param {(route: import('@playwright/test').Route) => Promise<void>} [end] what becomes of it then
 * @returns {Promise<() => void>} lets it through
 */
export async function holdBack(page, address, end = (route) => route.continue()) {
  /** @type {() => void} */
  let release = () => {};
  const held = new Promise((resolve) => {
    release = () => resolve(undefined);
  });
  await page.route(address, async (route) => {
    await held;
    await end(route);
  });
  return release;
}
