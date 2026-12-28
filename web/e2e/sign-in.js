// @ts-check
/** Signing a member in through the login page, as every case starts, and out again. */

/**
 * Pastes `token` into the sign-in form the page shows and sends it.
 * @param {import('@playwright/test').Page} page
 * @param {string} token
 * @returns {Promise<void>}
 */
export async function pasteToken(page, token) {
  await page.getByLabel('Paste your token').fill(token);
  await page.getByRole('button', { name: 'Sign in' }).click();
}

/**
 * Signs in on the login page with `token` and waits for Now, where signing in lands, to have
 * loaded, its scripts with it.
 * @param {import('@playwright/test').Page} page
 * @param {string} baseUrl
 * @param {string} token
 * @returns {Promise<void>}
 */
export async function signIn(page, baseUrl, token) {
  await page.goto(`${baseUrl}/ui/login`);
  await pasteToken(page, token);
  await page.waitForURL(`${baseUrl}/ui/`, { waitUntil: 'load' });
}

/**
 * Signs out on a page drawn in the frame, and waits for the page it leads to to have loaded, whose
 * script drops what the tab kept.
 * @param {import('@playwright/test').Page} page
 * @param {string} baseUrl
 * @returns {Promise<void>}
 */
export async function signOut(page, baseUrl) {
  await page.getByRole('button', { name: 'Sign out' }).click();
  await page.waitForURL(`${baseUrl}/ui/login?signed_out=1`, { waitUntil: 'load' });
}
