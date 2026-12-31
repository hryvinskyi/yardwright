// @ts-check
/**
 * The help, in a real browser: a person whose board is empty gets from there to the page about starting a
 * run by the keyboard alone, reads all of it on a phone too, and goes on to the other pages. The list of the
 * keys leads there as well, and what happens in the project leaves the page they read as it is. A picture is
 * the one in the colours that the person sees the pages in.
 */

import { expect, test } from './fixtures.js';
import { expectKept, markElement } from './same-document.js';
import { signIn } from './sign-in.js';
import { importItems } from './yw-api.js';

/** @typedef {import('@playwright/test').Page} Page */

/** The page that is read. @param {Page} page */
const article = (page) => page.getByRole('article');

/** Presses `Tab` until `link` has the focus. @param {Page} page @param {import('@playwright/test').Locator} link */
async function tabTo(page, link) {
  await expect(link).toBeVisible();
  for (let pressed = 0; pressed < 80; pressed += 1) {
    if (await link.evaluate((one) => one === document.activeElement)) {
      return;
    }
    await page.keyboard.press('Tab');
  }
  throw new Error('the keyboard does not reach the link');
}

test('an empty board leads to how a run starts, and the page is read by the keyboard on a phone', async ({ page, yw }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/kanban`);
  await tabTo(page, page.getByRole('link', { name: 'How your agents take an item' }));
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(`${yw.url}/ui/help/runs`);
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Start and stop a run');
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);

  await markElement(article(page));
  await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#42', title: 'Skip refunds', priority: 1 }]);
  await expect(page.locator('a[href="/ui/queue"] .k')).toHaveText('1');
  await expectKept(article(page));

  const pages = page.getByRole('navigation', { name: 'Pages of the help' });
  await tabTo(page, pages.getByRole('link', { name: 'All of the help' }));
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(`${yw.url}/ui/help`);
  await expect(article(page).getByRole('link', { name: 'Start and stop a run' })).toBeVisible();
});

test('a picture is the one in the colours the person sees, those of the system or those they chose', async ({ page, context, yw }) => {
  await signIn(page, yw.url, yw.memberToken);
  const picture = article(page).getByRole('img', { name: /^The form that claims an item/ });
  /** @param {'light' | 'dark'} colours */
  const shows = async (colours) => {
    await page.goto(`${yw.url}/ui/help/runs`);
    await expect(picture).toHaveAttribute('src', new RegExp(`/claim-${colours}\\.webp$`));
    await picture.scrollIntoViewIfNeeded();
    await expect.poll(() => picture.evaluate((one) => one instanceof HTMLImageElement && one.naturalWidth)).toBe(1472);
  };
  await page.emulateMedia({ colorScheme: 'dark' });
  await shows('dark');
  await context.addCookies([{ name: 'yw_theme', value: 'light', url: `${yw.url}/ui/` }]);
  await shows('light');
  await page.emulateMedia({ colorScheme: 'light' });
  await context.addCookies([{ name: 'yw_theme', value: 'dark', url: `${yw.url}/ui/` }]);
  await shows('dark');
});

test('the list of the keys leads to the help', async ({ page, yw }) => {
  await signIn(page, yw.url, yw.memberToken);
  await page.keyboard.press('?');
  await page.getByRole('dialog', { name: 'Keys' }).getByRole('link', { name: 'Read the help' }).press('Enter');
  await expect(page).toHaveURL(`${yw.url}/ui/help`);
});
