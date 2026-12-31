// @ts-check
/**
 * How a person arranges the board for themselves, in a real browser against the real server: they show
 * the cards of several people, whose names the address keeps; they order the cards, also from the other
 * end, and what changes stands where the order puts it without a reload; and they leave out subtasks and
 * where a run stands, in every tab of the browser, but for what waits for them or what they search for.
 */

import { expect, test } from './fixtures.js';
import { startRun } from './machine-api.js';
import { TITLES, seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';
import { importItems, putUnder, writeNote } from './yw-api.js';

/** @typedef {import('@playwright/test').Page} Page */

const EXPORT = 'Export orders';
const PRINT = 'Print a packing slip';

/** Signs alice in and opens the board. @param {Page} page @param {import('./server-process.js').RunningServer} yw */
async function openBoard(page, yw) {
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban`);
  await expect(page.getByRole('heading', { name: 'Kanban' })).toBeVisible();
}

/** The titles of the cards shown, in their order. @param {Page | import('@playwright/test').Locator} on */
const cards = (on) => on.locator('[data-card]');

/** @param {Page} page */
const ready = (page) => page.getByRole('region', { name: 'Ready' });

/** Whose cards the address asks for. @param {Page} page */
const who = (page) => new URL(page.url()).searchParams.get('who');

test('the cards of several people show together, and the address keeps whose they are', async ({ page, yw }) => {
  await seedWidgets(yw);
  await openBoard(page, yw);
  await page.getByRole('button', { name: 'Cards of: Anyone' }).click();
  await page.getByRole('checkbox', { name: 'alice' }).check();
  await page.getByRole('checkbox', { name: 'Nobody' }).check();
  await expect(cards(page)).toHaveText([TITLES.queued, TITLES.working]);
  expect(who(page)).toBe('alice,nobody');

  await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#4', title: EXPORT }]);
  await expect(cards(page)).toHaveCount(3);
  await expect(page.getByRole('checkbox', { name: 'Nobody' }), 'the list stays open when the board is read again').toBeFocused();

  await page.reload();
  await expect(cards(page)).toHaveCount(3);
  await page.getByRole('button', { name: 'Cards of: 2 people' }).click();
  await page.getByRole('checkbox', { name: 'alice' }).uncheck();
  await page.getByRole('checkbox', { name: 'Nobody' }).uncheck();
  await expect(cards(page)).toHaveCount(4);
  await expect(page.getByRole('button', { name: 'Cards of: Anyone' })).toBeVisible();
  expect(who(page)).toBeNull();
});

test('people and the cards of the viewer take the place of one another', async ({ page, yw }) => {
  await seedWidgets(yw);
  await openBoard(page, yw);
  await page.getByRole('link', { name: 'Mine', exact: true }).click();
  await page.getByRole('button', { name: 'Cards of: Anyone' }).click();
  await page.getByRole('checkbox', { name: 'bob' }).check();
  await expect(cards(page)).toHaveText([TITLES.review]);
  expect(who(page)).toBe('bob');

  await page.getByRole('checkbox', { name: 'alice' }).check();
  await page.getByRole('link', { name: 'Mine', exact: true }).click();
  await expect(cards(page)).toHaveText([TITLES.working]);
  expect(who(page)).toBe('me');
  await expect(page.getByRole('button', { name: 'Cards of: Anyone' })).toBeVisible();
});

test('unticking somebody who has no card left leaves the focus at the list of people', async ({ page, yw }) => {
  await seedWidgets(yw);
  await openBoard(page, yw);
  await page.goto(`${yw.url}/ui/kanban?who=alice,carol`);
  await page.getByRole('button', { name: 'Cards of: 2 people' }).click();
  await page.getByRole('checkbox', { name: 'carol' }).focus();
  await page.keyboard.press('Space');
  await expect(page.getByRole('checkbox', { name: 'carol' })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Cards of: alice' })).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(page.getByRole('checkbox', { name: 'Nobody' })).toBeFocused();
});

test('the card changed last goes first in its column and in the list, and the other way round', async ({ page, yw }) => {
  await seedWidgets(yw);
  const [exported = 0] = await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#4', title: EXPORT }]);
  await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#5', title: PRINT }]);
  await openBoard(page, yw);
  await expect(page.getByRole('button', { name: 'Reverse the order' }), 'the queue has no other end').toHaveCount(0);
  await page.getByLabel('Order the cards').selectOption('Last changed first');
  await expect(cards(ready(page))).toHaveText([PRINT, EXPORT, TITLES.queued]);

  await writeNote(yw.url, yw.memberToken, exported, 'Finance needs it by Monday.');
  await expect(cards(ready(page))).toHaveText([EXPORT, PRINT, TITLES.queued]);
  await page.getByRole('button', { name: 'Reverse the order' }).click();
  await expect(cards(ready(page))).toHaveText([TITLES.queued, PRINT, EXPORT]);
  await expect(page.getByRole('button', { name: 'Reverse the order' })).toHaveAttribute('aria-pressed', 'true');

  await page.getByRole('link', { name: 'List', exact: true }).click();
  await expect(cards(ready(page))).toHaveText([/Search invoices/, /Print a packing/, /Export orders/]);
  await page.getByLabel('Order the cards').selectOption('Queue order');
  expect(new URL(page.url()).searchParams.get('way')).toBeNull();
});

test('a card dropped inside Ready asks for its place while the column has another order', async ({ page, yw }) => {
  await seedWidgets(yw);
  await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#4', title: EXPORT }]);
  await openBoard(page, yw);
  await page.getByLabel('Order the cards').selectOption('Title A to Z');
  await expect(cards(ready(page))).toHaveText([EXPORT, TITLES.queued]);

  await cards(ready(page)).filter({ hasText: EXPORT }).hover();
  await page.mouse.down();
  await cards(ready(page)).filter({ hasText: TITLES.queued }).hover();
  await cards(ready(page)).filter({ hasText: TITLES.queued }).hover();
  await expect(ready(page)).toHaveClass(/over/);
  await expect(page.locator('.drop-line')).toHaveCount(0);
  await page.mouse.up();

  const form = page.getByRole('dialog', { name: 'Move widgets#4 in the queue' });
  await expect(form.getByLabel('Place').getByRole('option', { selected: true })).toHaveText('Choose a place…');
  await form.getByLabel('Why').fill('It is due first');
  await form.getByRole('button', { name: 'Move', exact: true }).click();
  await expect(form, 'nothing is sent without a place').toBeVisible();
  await form.getByLabel('Place').selectOption('First in the queue');
  await form.getByRole('button', { name: 'Move', exact: true }).click();
  await expect(form).toBeHidden();
});

test('subtasks are left out in every tab of the browser, but for those a person searches for', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const [exported = 0] = await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#4', title: EXPORT }]);
  await putUnder(yw.url, yw.adminToken, exported, seeded.working);
  await putUnder(yw.url, yw.adminToken, seeded.queued, seeded.working);
  await openBoard(page, yw);
  const other = await page.context().newPage();
  await other.goto(`${yw.url}/ui/kanban?view=list`);
  await expect(cards(other)).toHaveCount(4);

  await page.getByRole('button', { name: 'Show', exact: true }).click();
  await page.getByRole('checkbox', { name: 'Subtasks' }).uncheck();
  await expect(ready(page)).toContainText('2 subtasks are hidden here.');
  await expect(cards(page)).toHaveCount(2);
  await expect(cards(other)).toHaveCount(2);
  await expect(other.getByRole('button', { name: 'Show · 1 hidden' })).toBeVisible();

  await other.getByRole('button', { name: 'Cards of: Anyone' }).click();
  await other.getByRole('checkbox', { name: 'Nobody' }).check();
  await other.keyboard.press('Escape');
  await expect(cards(other)).toHaveCount(0);
  const none = other.getByText('2 subtasks are hidden here.');
  await none.getByRole('button', { name: 'Clear filters' }).click();
  await expect(cards(other)).toHaveCount(2);

  await other.getByRole('searchbox', { name: 'Find a card' }).fill('orders');
  await expect(cards(other)).toHaveText([/Export orders/]);
  await page.reload();
  await expect(ready(page)).toContainText('2 subtasks are hidden here.');
  await page.getByRole('button', { name: 'Show · 1 hidden' }).click();
  await page.getByRole('button', { name: 'Show all' }).click();
  await expect(cards(page)).toHaveCount(4);
});

test('on a phone the closed filters say that something behind them is set', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await putUnder(yw.url, yw.adminToken, seeded.queued, seeded.working);
  await page.setViewportSize({ width: 390, height: 844 });
  await openBoard(page, yw);
  const filters = page.getByRole('button', { name: /^Filters/ });
  const set = page.getByRole('button', { name: 'Filters · 1 set' });
  await expect(filters).toHaveAccessibleName('Filters');
  await filters.click();
  await page.getByLabel('Order the cards').selectOption('Title A to Z');
  await expect(set).toBeVisible();
  await page.getByLabel('Order the cards').selectOption('Queue order');
  await expect(filters).toHaveAccessibleName('Filters');

  for (const name of ['Subtasks', 'History']) {
    await page.getByRole('button', { name: 'Show', exact: true }).click();
    await page.getByRole('checkbox', { name }).uncheck();
    await expect(set, name).toBeVisible();
    await page.getByRole('button', { name: 'Show all' }).click();
    await page.keyboard.press('Escape');
    await expect(filters, name).toHaveAccessibleName('Filters');
  }
});

test('a card without the details of its run still says how the work stands, and keeps its pull request', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-mac', 'r-00000000000a');
  await report({ state: 'implementing', round: 2, checks: { passed: 4, total: 5 } });
  await openBoard(page, yw);
  const working = page.getByRole('article').filter({ hasText: TITLES.queued });
  await expect(working).toContainText('Round 2 · 4 of 5 checks passed');
  await expect(working).toContainText('Implementing');

  await page.getByRole('button', { name: 'Show', exact: true }).click();
  await page.getByRole('checkbox', { name: 'Run details' }).uncheck();
  await expect(working).not.toContainText('checks passed');
  await expect(working).toContainText('Implementing');
  await expect(page.getByRole('article').filter({ hasText: TITLES.review }).getByRole('link', { name: /^Pull request acme\/widgets ?#12 ?, open$/ }))
    .toHaveAttribute('href', 'https://github.com/acme/widgets/pull/12');
});
