// @ts-check
/**
 * What a person is told of a newer yw on the server, in a real browser: Now and the settings lead to the
 * page of the releases, and nothing speaks of it any more once it was read, or once the person wants none
 * of it.
 */

import { expect, test } from './fixtures.js';
import { signIn } from './sign-in.js';

/** Where the browser keeps the release that was read of. */
const READ = 'yw.release-read';

/** @param {import('@playwright/test').Page} page */
const strip = (page) => page.getByRole('note').filter({ hasText: /This server runs yw \d+\.\d+\.\d+ now/ });

/** Has the browser come from an earlier release. @param {import('@playwright/test').Page} page */
const usedAnEarlierOne = (page) => page.evaluate((name) => window.localStorage.setItem(name, '0.0.1'), READ);

test('who used an earlier release is led to what is new, until they read it', async ({ page, yw }) => {
  await signIn(page, yw.url, yw.memberToken);
  await expect(page.getByRole('heading', { name: 'Get started' })).toBeVisible();
  await expect(strip(page), 'somebody new is told nothing').toBeHidden();

  await usedAnEarlierOne(page);
  await page.reload();
  await expect(strip(page)).toBeVisible();
  await page.getByRole('link', { name: 'Settings' }).click();
  await expect(page.getByText('not read yet')).toBeVisible();
  await page.getByRole('link', { name: 'What is new' }).click();
  await expect(page.getByRole('heading', { level: 1, name: 'What is new' })).toBeVisible();
  await expect(page.getByRole('heading', { level: 2 }).first()).toHaveText(/^\d+\.\d+\.\d+ \(\d{4}-\d{2}-\d{2}\)$/);

  await page.getByRole('link', { name: /^Now/ }).click();
  await expect(page.getByRole('heading', { name: 'Get started' })).toBeVisible();
  await expect(strip(page)).toBeHidden();
});

test('the strip can be hidden without reading, in every tab', async ({ page, context, yw }) => {
  await signIn(page, yw.url, yw.memberToken);
  await usedAnEarlierOne(page);
  await page.reload();
  const beside = await context.newPage();
  await beside.goto(`${yw.url}/ui/`);
  await expect(strip(beside)).toBeVisible();
  await strip(page).getByRole('button', { name: 'Hide' }).press('Enter');
  await expect(strip(page)).toBeHidden();
  await expect(page.getByRole('heading', { level: 1 })).toBeFocused();
  await expect(strip(beside)).toBeHidden();
});
