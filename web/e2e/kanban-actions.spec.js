// @ts-check
/**
 * What the window and the menus of an item offer beside moving it, in a real browser against the real
 * server: a new item filled in from another, which creates nothing by itself and leaves the text of a
 * new item alone; the pull request of one's own work, recorded and taken back; a message to whoever
 * holds the item; none of it in a project that can only be read; and all of it on a phone.
 */

import { expect, test } from './fixtures.js';
import { openItem, part, windowOf } from './item-window.js';
import { moveProjects } from './move-project.js';
import { TITLES, seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';
import { claimFrom, describeItem, importItems } from './yw-api.js';

/** The card of an item. @param {import('@playwright/test').Page} page @param {string} title */
const card = (page, title) => page.getByRole('article').filter({ hasText: title });

test('a copy is filled in from its item, asks how the two relate, and leaves the text of a new item alone', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await describeItem(yw.url, yw.adminToken, seeded.queued, 'By name and by number');
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/kanban`);
  const blank = page.getByRole('dialog', { name: 'New item', exact: true });
  await page.getByRole('button', { name: 'New item' }).click();
  await blank.getByLabel('Title').fill('Export orders');
  await page.keyboard.press('Escape');

  await page.getByRole('button', { name: /^Waiting/ }).click();
  await card(page, TITLES.queued).getByRole('button', { name: 'Actions for widgets#3' }).click();
  await page.getByRole('menuitem', { name: 'Duplicate it…' }).click();
  const copy = page.getByRole('dialog', { name: 'New item like widgets#3' });
  await expect(copy.getByLabel('Title')).toHaveValue(TITLES.queued);
  await expect(copy.getByLabel('Title')).toBeFocused();
  await expect(copy.getByLabel('What has to be true')).toHaveValue('By name and by number');
  await expect(copy.getByLabel('Priority')).toHaveValue('1');
  await expect(card(page, TITLES.queued)).toHaveCount(1);

  await copy.getByRole('button', { name: 'Create' }).click();
  await copy.getByLabel(TITLES.queued).selectOption('Different work');
  await copy.getByRole('button', { name: 'Create' }).click();
  await expect(copy).toBeHidden();
  await expect(card(page, TITLES.queued)).toHaveCount(2);

  await page.getByRole('button', { name: 'New item' }).click();
  await expect(blank.getByLabel('Title')).toHaveValue('Export orders');
});

test('a holder drags their work to Review with its pull request, and takes one back that was wrong', async ({ page, yw }) => {
  await seedWidgets(yw);
  const [export_ = 0] = await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#4', title: 'Export orders' }]);
  await claimFrom(yw.url, yw.memberToken, export_, 'bob-desk');
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/kanban`);
  const review = page.getByRole('region', { name: 'Review' });
  await card(page, 'Export orders').dragTo(review);
  const form = page.getByRole('dialog', { name: 'Record a pull request of widgets#4' });
  await form.getByRole('textbox', { name: 'Pull request' }).fill('acme/unknown#73');
  await form.getByRole('button', { name: 'Record' }).click();
  await expect(form.getByRole('alert')).toContainText('acme/unknown');
  await expect(form.getByRole('textbox', { name: 'Pull request' })).toHaveValue('acme/unknown#73');
  await form.getByRole('textbox', { name: 'Pull request' }).fill('https://github.com/acme/widgets/pull/73');
  await form.getByRole('button', { name: 'Record' }).click();
  await expect(review).toContainText('Export orders');

  await page.getByRole('link', { name: 'Export orders' }).click();
  const sheet = windowOf(page, 'widgets#4');
  await part(sheet, 'Pull requests').getByRole('button', { name: 'Take back widgets#73' }).click();
  await page.getByRole('dialog', { name: 'Take back a pull request' }).getByRole('button', { name: 'Take it back' }).click();
  await expect(sheet.locator('.sheet__top')).toContainText('Working');
});

test('a message written in the window of an item reaches its holder’s Inbox and names the item', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await openItem(page, yw, seeded.working);
  await windowOf(page, 'widgets#1').getByRole('button', { name: 'Write to alice…' }).click();
  const form = page.getByRole('dialog', { name: 'Write to alice' });
  await form.getByLabel('Message').fill('Do you round half up?');
  await form.getByRole('button', { name: 'Send' }).click();
  await expect(page.getByRole('status').filter({ hasText: 'Sent to alice' })).toBeVisible();

  await page.context().clearCookies();
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/inbox`);
  await page.getByRole('link', { name: new RegExp(TITLES.working) }).first().click();
  await expect(page.locator('main')).toContainText('Do you round half up?');
  await expect(page.locator('main').getByRole('link', { name: 'widgets#1' }).first()).toBeVisible();
});

test('a project that can only be read shows the item and offers to change nothing', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#4', title: 'Export orders' }]);
  moveProjects(yw.database);
  await openItem(page, yw, seeded.review);
  const sheet = windowOf(page, 'widgets#2');
  await expect(part(sheet, 'Pull requests')).toContainText('widgets#12');
  await expect(sheet.getByRole('button')).toHaveText(['Copy link', '×']);
  await sheet.getByRole('button', { name: 'Close' }).click();
  await page.getByRole('link', { name: 'List', exact: true }).click();
  await expect(page.getByRole('link', { name: 'Export orders' })).toBeVisible();
  await expect(page.getByRole('button', { name: /^Actions for/ })).toHaveCount(0);

  await page.getByRole('link', { name: 'Export orders' }).focus();
  await page.keyboard.press('ControlOrMeta+k');
  const does = page.getByRole('dialog', { name: 'Search, or do something' }).getByRole('option');
  await expect(does.filter({ hasText: 'Go to Inbox' })).toHaveCount(1);
  await expect(does.filter({ hasText: 'New item' })).toHaveCount(0);
  await expect(does.filter({ hasText: 'Export orders' })).toHaveCount(0);
});

test('on a phone the window of an item does not scroll sideways, and its forms take the whole screen', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await page.setViewportSize({ width: 390, height: 844 });
  await openItem(page, yw, seeded.review);
  await windowOf(page, 'widgets#2').getByRole('button', { name: 'Add a subtask…' }).click();
  const form = page.getByRole('dialog', { name: 'New subtask' });
  await expect(form).toBeVisible();
  expect(await form.boundingBox()).toEqual({ x: 0, y: 0, width: 390, height: 844 });
  await page.keyboard.press('Escape');
  const wide = await page.locator('.sheet, .sheet__body').evaluateAll((all) => all.some((one) => one.scrollWidth > one.clientWidth));
  expect(wide).toBe(false);
});
