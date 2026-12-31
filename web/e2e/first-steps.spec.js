// @ts-check
/**
 * The card on Now that leads a new member to their first run, in a real browser: a step ticks itself off
 * while the page is open; the card can be hidden, stays hidden on the next visit, and the settings show it
 * again; and it goes once the last step is taken.
 */

import { expect, test } from './fixtures.js';
import { hearAll, runOn } from './machine-api.js';
import { CHECKOUT, MACHINE } from './run-machine.js';
import { signIn } from './sign-in.js';
import { importItems } from './yw-api.js';

/** How long the card lets pass between two reads, in milliseconds. */
const BETWEEN_READS = 15_000;

/** @param {import('@playwright/test').Page} page */
const card = (page) => page.getByRole('region', { name: 'Get started' });

/** The steps that are ticked off. @param {import('@playwright/test').Page} page */
const done = (page) => card(page).getByRole('listitem').filter({ hasText: ': done' });

test('a step is ticked off on the open page once the machine listens, and the card goes with the last one', async ({ page, yw }) => {
  await page.clock.install();
  await signIn(page, yw.url, yw.memberToken);
  await expect(card(page)).toBeVisible();
  await expect(done(page)).toHaveCount(0);

  await hearAll(yw.url, yw.memberToken, CHECKOUT, MACHINE, { lacks: ['forge_tool'] });
  await page.clock.runFor(BETWEEN_READS);
  await expect(done(page)).toHaveText([/^Sign in on your computer/, /^Have your computer listen/]);
  await expect(card(page)).toContainText('alice-laptop listens, but gh is not installed.');

  const [item] = await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#42', title: 'Skip refunds', priority: 1 }]);
  if (item === undefined) {
    throw new Error('the import made no item');
  }
  await runOn(yw.url, yw.memberToken, item, 'r-0123456789ab')({ state: 'waiting_for_ci' });
  await page.clock.runFor(BETWEEN_READS);
  await expect(card(page)).toBeHidden();
});

test('a card that was hidden stays away until the settings show it again', async ({ page, yw }) => {
  await signIn(page, yw.url, yw.memberToken);
  await card(page).getByRole('button', { name: 'Hide' }).press('Enter');
  await expect(card(page)).toBeHidden();
  await expect(page.getByRole('heading', { level: 1 })).toBeFocused();
  await page.reload();
  await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
  await expect(card(page)).toBeHidden();

  await page.getByRole('link', { name: 'Settings' }).click();
  await page.getByRole('checkbox', { name: 'Show the first steps on Now until each is taken' }).check();
  await page.getByRole('link', { name: /^Now/ }).click();
  await expect(card(page)).toBeVisible();
});
