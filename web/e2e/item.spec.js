// @ts-check
/**
 * An item's page in a real browser: the title in a claim's inspector opens it, it shows the item with
 * its pull request, its claim and its history, and it reports no content security policy violation
 * (the page fixture fails the case on one). Its description and its notes have their marks drawn, and
 * when somebody writes another note the page shows it so, where the reader was: a line of code they
 * scroll with the keys keeps the focus and its place.
 */

import { expect, test } from './fixtures.js';
import { TITLES, seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';
import { describeItem, writeNote } from './yw-api.js';

test("the title in a claim's inspector opens the item's page, which reports no policy violation", async ({
  page,
  yw,
}) => {
  const seeded = await seedWidgets(yw);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/claims/${seeded.review}`);

  await page.locator('[data-region="inspector"] [data-inspector-heading] a').click();

  await expect(page).toHaveURL(`${yw.url}/ui/items/${seeded.review}`);
  const item = page.locator('[data-region="list"]');
  await expect(item.locator('h1')).toHaveText(TITLES.review);
  await expect(item).toContainText('Pull requests · 1');
  await expect(item.locator('a[href="https://github.com/acme/widgets/pull/12"]')).toBeVisible();
  await expect(item.getByRole('link', { name: 'See the claim' })).toHaveAttribute(
    'href',
    `/ui/claims/${seeded.review}`,
  );
  await expect(item).toContainText('started a review');
});

test('the description and the notes have their marks drawn, and a note that arrives leaves the reader where they were', async ({
  page,
  yw,
}) => {
  const { queued } = await seedWidgets(yw);
  // A list is taller with its marks drawn than as it was typed.
  const rows = Array.from({ length: 200 }, (_, at) => `- row ${at}`);
  await describeItem(yw.url, yw.adminToken, queued, ['## Rows', ...rows].join('\n'));
  const code = 'x'.repeat(300);
  await writeNote(yw.url, yw.memberToken, queued, `See api:billing:\n1. \`round.rs\`\n2. the **totals**\n\`\`\`\n${code}\n\`\`\``);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/items/${queued}`);
  const pane = page.locator('[data-region="list"]');
  /** @param {string} name */
  const section = (name) => pane.locator('.blk').filter({ has: page.getByRole('heading', { name }) });
  await expect(section('Description').getByRole('heading', { name: 'Rows' })).toBeVisible();
  await expect(section('Description').locator('li')).toHaveCount(rows.length);
  const notes = section('Notes').locator('.fmt');
  await expect(notes).toHaveText(`See api:billing:round.rsthe totals${code}`);
  await expect(notes.getByRole('link', { name: 'api:billing' })).toHaveAttribute('href', '/ui/areas/api:billing');
  await expect(notes.locator('ol code')).toHaveText('round.rs');
  await expect(notes.locator('ol > li').first(), 'a list keeps its numbers in a row of the page').toHaveCSS('display', 'list-item');
  expect(await pane.evaluate((element) => element.scrollWidth - element.clientWidth), 'nothing is wider than the page').toBe(0);

  const block = notes.getByRole('group', { name: 'Code' });
  await block.focus();
  await page.keyboard.press('ArrowRight');
  await expect.poll(() => block.evaluate((element) => element.scrollLeft)).toBeGreaterThan(0);
  const scrolled = await pane.evaluate((element) => {
    element.scrollTop = element.scrollHeight;
    return element.scrollTop;
  });
  expect(scrolled).toBeGreaterThan(0);
  await writeNote(yw.url, yw.memberToken, queued, '- and the ~~old~~ rates');
  await expect(notes.filter({ hasText: 'rates' })).toHaveText('and the old rates');
  await expect(section('Description').locator('li')).toHaveCount(rows.length);
  expect(await pane.evaluate((element) => element.scrollTop)).toBe(scrolled);
  await expect(block).toBeFocused();
  expect(await block.evaluate((element) => element.scrollLeft)).toBeGreaterThan(0);
});
