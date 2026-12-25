// @ts-check
/** Following an item from its window, and the news of it in the Inbox. */

import { expect, test } from './fixtures.js';
import { openItem, windowOf } from './item-window.js';
import { TITLES, seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';
import { writeNote } from './yw-api.js';

/** How much waits in Inbox, as the navigation counts it. @param {import('@playwright/test').Page} page */
const inboxCount = (page) => page.locator('[data-region="rail"]').getByRole('link', { name: /^Inbox/ }).locator('.k');

test('who follows an item reads what others did to it in News, and opening the item from there reads it', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  const follow = sheet.getByRole('button', { name: 'Follow', exact: true });
  await writeNote(yw.url, yw.adminToken, queued, 'Before anybody followed.');
  await follow.click();
  const following = sheet.getByRole('button', { name: 'Following', exact: true });
  await expect(following).toBeFocused();
  for (const text of ['Half up?', 'Or even?']) {
    await writeNote(yw.url, yw.adminToken, queued, text);
  }

  const news = `${yw.url}/ui/inbox?tab=news`;
  const tab = page.getByRole('navigation', { name: 'Conversations' }).getByRole('link', { name: /^News/ }).locator('.k');
  const rows = page.locator('.row').filter({ hasText: TITLES.queued });
  await page.goto(news);
  await expect(rows).toHaveCount(2);
  await expect(rows.first()).toContainText('alice wrote a note');
  await expect(tab).toHaveText('2');

  const beside = await page.context().newPage();
  await beside.goto(`${yw.url}/ui/kanban`);
  const waiting = Number(await inboxCount(beside).textContent());
  await page.route('**/ui/news/read', async (route) => {
    await new Promise((resolve) => { setTimeout(resolve, 300); });
    await route.continue();
  });
  await rows.first().getByRole('link', { name: TITLES.queued }).click();
  await expect(sheet.locator('h2')).toHaveText(TITLES.queued);
  await expect(inboxCount(page)).toHaveText(String(waiting - 1));
  await expect(inboxCount(beside)).toHaveText(String(waiting - 1));
  await page.goto(news);
  await expect(tab).toHaveText('1');
  await rows.last().getByRole('button', { name: 'Mark as read' }).click();
  await expect(tab).toHaveText('0');
  await expect(inboxCount(beside)).toHaveText(String(waiting - 2));
  await beside.close();

  await writeNote(yw.url, yw.adminToken, queued, 'Half to even.');
  await expect(tab).toHaveText('1');
  const opened = page.context().waitForEvent('page');
  await rows.first().getByRole('link', { name: TITLES.queued }).click({ modifiers: ['ControlOrMeta'] });
  const another = await opened;
  await expect(inboxCount(another)).toHaveText(String(waiting - 2));
  await another.close();
  await expect(rows.getByRole('button', { name: 'Mark as read' })).toHaveCount(0);
  await expect(tab).toHaveText('0');

  await page.goto(`${yw.url}/ui/kanban/items/${queued}`);
  await following.click();
  await expect(follow).toBeFocused();
  await writeNote(yw.url, yw.adminToken, queued, 'After they stopped.');
  await page.goto(news);
  await expect(tab).toHaveText('0');
  await expect(rows).toHaveCount(0);
});

test('without scripts news is marked read by its buttons', async ({ browser, yw }) => {
  const { review } = await seedWidgets(yw);
  await writeNote(yw.url, yw.adminToken, review, 'Half up?');
  await writeNote(yw.url, yw.adminToken, review, 'Or even?');
  const plain = await browser.newContext({ javaScriptEnabled: false });
  const page = await plain.newPage();
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/inbox?tab=news`);
  const marks = page.getByRole('button', { name: 'Mark as read' });
  await expect(marks).toHaveCount(2);
  await marks.first().click();
  await expect(marks).toHaveCount(1);
  await page.getByRole('button', { name: 'Mark all as read' }).click();
  await expect(marks).toHaveCount(0);
  await plain.close();
});
