// @ts-check
/** The window of an item over the board, for the cases that work in it. */

import { expect } from './fixtures.js';
import { signIn } from './sign-in.js';

/** @typedef {import('@playwright/test').Page} Page */

/**
 * Signs bob in and opens the window of an item.
 * @param {Page} page
 * @param {import('./server-process.js').RunningServer} yw
 * @param {number} item
 */
export async function openItem(page, yw, item) {
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/kanban/items/${item}`);
  await expect(page.locator('.sheet h2')).toBeVisible();
}

/** The window of an item by its short name. @param {Page} page @param {string} name */
export const windowOf = (page, name) => page.getByRole('dialog', { name: `Item ${name}`, exact: true });

/** A titled part of a window. @param {import('@playwright/test').Locator} sheet @param {string} title */
export const part = (sheet, title) => sheet.locator('.blk').filter({ has: sheet.page().getByRole('heading', { name: title, exact: true }) });
