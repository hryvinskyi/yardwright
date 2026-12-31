// @ts-check
/**
 * Doing one thing with several cards of the board, in a real browser against the real server: cards are
 * marked with the keys and with their boxes, the bar under the board says what can be done with them, and
 * its form names what is left out. One reason goes to every item; what the server refuses stays in the
 * form with its words, and a person can stop the rest. On a phone the bar is in sight. A project that can
 * only be read has none of it. And how the board itself looks: a column hidden in this browser stays
 * hidden, unless a card in it waits for the person, and a new item starts from the heading of Ready.
 */

import { expect, test } from './fixtures.js';
import { holdBack } from './hold-back.js';
import { askFromRun } from './machine-api.js';
import { moveProjects } from './move-project.js';
import { TITLES, seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';
import { claimFrom, completeItem, importItems } from './yw-api.js';

/** @typedef {import('@playwright/test').Page} Page */
/** @typedef {import('./server-process.js').RunningServer} RunningServer */

const EXPORT = 'Export orders';
const EXPLAIN = 'Explain a failed payment';
const PRINT = 'Print a packing slip';

/**
 * Adds three items that stand one under another in Ready.
 * @param {RunningServer} yw
 * @returns {Promise<[number, number, number]>}
 */
async function threeReady(yw) {
  const [first = 0, second = 0, third = 0] = await importItems(yw.url, yw.adminToken, [
    { ref: 'gh:acme/widgets#4', title: EXPORT, priority: 3 },
    { ref: 'gh:acme/widgets#5', title: EXPLAIN, priority: 3 },
    { ref: 'gh:acme/widgets#6', title: PRINT, priority: 3 },
  ]);
  return [first, second, third];
}

/** Signs bob in and opens the board. @param {Page} page @param {RunningServer} yw @param {string} [path] */
async function openBoard(page, yw, path = '/ui/kanban') {
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}${path}`);
  await expect(page.getByRole('heading', { name: 'Kanban' })).toBeVisible();
  await expect(link(page, EXPORT)).toBeVisible();
}

/** @param {Page} page @param {string} title */
const link = (page, title) => page.getByRole('link', { name: title });

/** The box that marks an item. @param {Page} page @param {number} ticket */
const box = (page, ticket) => page.getByRole('checkbox', { name: `Mark widgets#${ticket}` });

/** The boxes that are ticked, by their names. @param {Page} page */
const marked = (page) => page.locator('.card__mark:checked');

/** What can be done with the marked cards. @param {Page} page */
const bar = (page) => page.getByRole('group', { name: 'Marked cards' });

/** How many are marked, as it is told. @param {Page} page @param {string} words */
const told = (page, words) => page.getByRole('status').filter({ hasText: words });

test('cards marked with the keys are dropped for one reason, and what somebody holds is left out and stays marked', async ({ page, yw }) => {
  await seedWidgets(yw);
  const [first, second] = await threeReady(yw);
  await openBoard(page, yw);

  await page.keyboard.press('Shift+ArrowDown');
  await expect(link(page, EXPORT), 'from no card it only goes to the first one').toBeFocused();
  await expect(bar(page)).toHaveCount(0);
  await page.keyboard.press('Shift+J');
  await page.keyboard.press('Shift+ArrowDown');
  await expect(told(page, '3 cards marked')).toBeVisible();
  await expect(link(page, PRINT)).toBeFocused();
  await page.keyboard.press('Shift+K');
  await expect(told(page, '2 cards marked')).toBeVisible();
  await link(page, TITLES.review).focus();
  await page.keyboard.down('x');
  await page.keyboard.down('x');
  await page.keyboard.up('x');
  await expect(bar(page).getByRole('button'), 'a key that is held marks the card once').toHaveText(['Priority…', 'Hold… for 2 of 3', 'Release… for 1 of 3', 'Hand to QA… for 1 of 3', 'Drop… for 2 of 3']);

  await page.getByRole('article').filter({ hasText: TITLES.review }).getByRole('button', { name: 'Actions for widgets#2' }).click();
  await expect(page.getByRole('menuitem', { name: 'Move…' }), 'the key goes to the bar now').toHaveText('Move…');
  await page.keyboard.press('Escape');
  await page.keyboard.press('m');
  await expect(bar(page).getByRole('button', { name: /^Priority/ })).toBeFocused();
  await page.keyboard.press('ControlOrMeta+k');
  const does = page.getByRole('dialog', { name: 'Search, or do something' }).getByRole('option');
  await expect(does.first()).toContainText('Priority…');
  await page.keyboard.press('Escape');

  await bar(page).getByRole('button', { name: /^Drop/ }).click();
  const form = page.getByRole('dialog', { name: 'Drop 2 items' });
  await expect(form.getByRole('list', { name: 'Done with' }).getByRole('listitem')).toHaveText([/Export orders/, /Explain a failed payment/]);
  await expect(form.getByRole('list', { name: 'Left out' })).toContainText('You hold it. Release it first.');
  await form.getByLabel('Why').fill('Nobody needs them any more');
  await form.getByRole('button', { name: 'Drop', exact: true }).click();

  await expect(form).toBeHidden();
  await expect(told(page, '2 items are dropped.')).toBeVisible();
  await expect(marked(page)).toHaveAccessibleName('Mark widgets#2');
  await expect(link(page, TITLES.review), 'the focus goes to what is still marked').toBeFocused();
  for (const item of [first, second]) {
    await page.goto(`${yw.url}/ui/kanban/items/${item}`);
    await expect(page.locator('.sheet')).toContainText('Nobody needs them any more');
  }
});

test('a box marks its card without opening it, with Shift the cards up to it, and Escape takes the marks away', async ({ page, yw }) => {
  await seedWidgets(yw);
  await threeReady(yw);
  await openBoard(page, yw);

  await box(page, 4).click();
  await expect(page.locator('.sheet')).toHaveCount(0);
  await box(page, 6).click({ modifiers: ['Shift'] });
  await expect(told(page, '3 cards marked')).toBeVisible();
  expect(await page.evaluate(() => getSelection()?.toString())).toBe('');

  const refusal = page.getByRole('alert').filter({ hasText: /\S/ });
  await page.getByRole('article').filter({ hasText: EXPORT }).dragTo(page.getByRole('region', { name: 'Checks' }));
  await expect(refusal).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(refusal).toHaveCount(0);
  await expect(told(page, '3 cards marked'), 'the first Escape takes the refusal away alone').toBeVisible();
  await page.keyboard.press('Escape');
  await expect(marked(page)).toHaveCount(0);
  await expect(link(page, EXPORT)).toBeFocused();

  await page.keyboard.press('ControlOrMeta+a');
  await expect(told(page, '5 cards marked'), 'what lies on a folded shelf is not drawn').toBeVisible();
  await page.getByRole('link', { name: 'List', exact: true }).click();
  await expect(told(page, '5 cards marked')).toBeVisible();
  const search = page.getByRole('searchbox', { name: 'Find a card' });
  await search.fill('payment');
  await expect(told(page, '1 card marked')).toBeVisible();
  await search.fill('');
  await expect(link(page, EXPORT)).toBeVisible();
  await search.press('ControlOrMeta+a');
  await expect(told(page, '1 card marked'), 'in a field the key is about its text').toBeVisible();

  await page.reload();
  await expect(link(page, EXPLAIN)).toBeVisible();
  await page.keyboard.press('ControlOrMeta+a');
  expect(await page.evaluate(() => getSelection()?.toString()), 'with no card at hand the browser selects the page').toContain(EXPLAIN);
  await expect(marked(page)).toHaveCount(0);
});

test('an item the server refuses stays in the form with its words, marked or not, and the others are done', async ({ page, yw }) => {
  await seedWidgets(yw);
  const [first, second] = await threeReady(yw);
  await openBoard(page, yw);
  await box(page, 4).click();
  await box(page, 6).click({ modifiers: ['Shift'] });
  await bar(page).getByRole('button', { name: 'Drop…' }).click();
  // While the requests are on their way somebody takes the first item, and does the second.
  await page.route(`**/ui/api/items/${first}/drop`, async (route) => {
    await claimFrom(yw.url, yw.adminToken, first, 'alice-laptop');
    await route.continue();
  });
  await page.route(`**/ui/api/items/${second}/drop`, async (route) => {
    await claimFrom(yw.url, yw.adminToken, second, 'alice-desk');
    await completeItem(yw.url, yw.adminToken, second);
    await route.continue();
  });
  const form = page.getByRole('dialog', { name: /^Drop \d items?$/ });
  await form.getByLabel('Why').fill('Nobody needs them any more');
  await form.getByRole('button', { name: 'Drop', exact: true }).click();

  await expect(form).toContainText('1 item is dropped.');
  await expect(form.getByRole('listitem').filter({ hasText: EXPORT })).toContainText('The item is claimed');
  await expect(form.getByRole('list', { name: 'Not marked any more' }).getByRole('listitem').filter({ hasText: EXPLAIN })).toContainText('already done or dropped');
  await expect(form.getByLabel('Why')).toHaveValue('Nobody needs them any more');
  await form.getByRole('button', { name: 'Cancel' }).click();
  await expect(marked(page)).toHaveAccessibleName('Mark widgets#4');
  await expect(link(page, EXPORT), 'the button of the form went, and the focus goes to what is marked').toBeFocused();
});

test('the form of the priority has the one that all the cards share, and none where they differ', async ({ page, yw }) => {
  await seedWidgets(yw);
  await threeReady(yw);
  await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#7', title: 'Weigh a parcel', priority: 0 }]);
  await openBoard(page, yw);
  await box(page, 4).click();
  await box(page, 5).click();
  const change = bar(page).getByRole('button', { name: 'Priority…' });
  await change.click();
  const priority = page.getByRole('dialog', { name: /^Change the priority/ }).getByRole('combobox');
  await expect(priority).toHaveValue('3');
  await page.keyboard.press('Escape');
  await expect(change, 'a form that is put away gives the focus back to its button').toBeFocused();
  await box(page, 7).click();
  await change.click();
  await expect(priority).toHaveValue('');
});

test('Escape, also twice in a row, only stops what is being sent, and the form says how far it came', async ({ page, yw }) => {
  await seedWidgets(yw);
  const [first] = await threeReady(yw);
  await openBoard(page, yw);
  await box(page, 4).click();
  await box(page, 6).click({ modifiers: ['Shift'] });
  await bar(page).getByRole('button', { name: 'Hold…' }).click();
  const form = page.getByRole('dialog', { name: /^Hold/ });
  await form.getByLabel('What it waits for').fill('The new rates');
  const release = await holdBack(page, `**/ui/api/items/${first}/holds`);
  await form.getByRole('button', { name: 'Hold', exact: true }).click();
  await expect(form).toContainText('Sending 1 of 3…');
  await page.keyboard.press('Escape');
  await page.keyboard.press('Escape');
  await expect(form).toBeVisible();
  release();

  await expect(form).toContainText('Stopped. 2 items were not sent.');
  await expect(form).toContainText('1 item is held back.');
  await expect(form.getByRole('listitem').filter({ hasText: PRINT })).toContainText('Not sent.');
  await page.keyboard.press('Escape');
  await expect(form).toHaveCount(0);
  await expect(told(page, '2 cards marked')).toBeVisible();
});

test('in a project that can only be read no card is marked, and no key is said to', async ({ page, yw }) => {
  await seedWidgets(yw);
  await threeReady(yw);
  moveProjects(yw.database);
  await openBoard(page, yw);
  await expect(page.getByRole('checkbox')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Add to Ready' })).toHaveCount(0);
  await link(page, EXPORT).focus();
  await page.keyboard.press('x');
  await page.keyboard.press('Shift+ArrowDown');
  await expect(link(page, EXPLAIN), 'with Shift an arrow only goes on').toBeFocused();
  await expect(bar(page)).toHaveCount(0);
  await page.keyboard.press('?');
  const keys = page.getByRole('dialog', { name: 'Keys' });
  await expect(keys).toContainText('Go from card to card');
  await expect(keys).not.toContainText(/mark/i);
});

test.describe('on a phone', () => {
  test.use({ hasTouch: true, isMobile: true, viewport: { width: 390, height: 844 } });

  test('the boxes and the bar are in sight, and the board does not scroll sideways', async ({ page, yw }) => {
    await seedWidgets(yw);
    await threeReady(yw);
    await importItems(yw.url, yw.adminToken, Array.from({ length: 12 }, (_, at) => ({ ref: `gh:acme/widgets#${at + 20}`, title: `Tidy page ${at + 1}`, priority: 3 })));
    await openBoard(page, yw);
    await expect(box(page, 4)).toHaveCSS('opacity', '1');
    await box(page, 4).tap();
    await expect(page.locator('.sheet')).toHaveCount(0);
    await expect(bar(page).getByRole('button', { name: 'Priority…' })).toBeInViewport({ ratio: 1 });
    expect(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)).toBe(false);
  });

  test('a hidden column is not among those to choose from, and the first of the others shows in its place', async ({ page, yw }) => {
    await seedWidgets(yw);
    await threeReady(yw);
    await openBoard(page, yw);
    await page.getByRole('button', { name: 'Filters' }).tap();
    const isWider = () => page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth);
    await page.getByRole('button', { name: 'Cards of: Anyone' }).tap();
    await expect(page.getByRole('checkbox', { name: 'Nobody' })).toBeInViewport({ ratio: 1 });
    expect(await isWider(), 'the list of people stays on the page').toBe(false);
    await page.getByRole('button', { name: 'Cards of: Anyone' }).tap();
    await page.getByRole('button', { name: 'Show', exact: true }).tap();
    expect(await isWider(), 'and so does what the board shows').toBe(false);
    await page.getByRole('checkbox', { name: 'Ready', exact: true }).uncheck();
    await expect(link(page, TITLES.working)).toBeVisible();
    await expect(page.getByRole('combobox', { name: 'Column' }).getByRole('option').filter({ hasText: 'Ready' })).toHaveCount(0);
  });
});

test('a hidden column stays away after a reload, keeps its cards in the list, and shows when one of them waits for the person', async ({ page, yw }) => {
  await seedWidgets(yw);
  const [, , slip] = await threeReady(yw);
  await claimFrom(yw.url, yw.memberToken, slip, 'bob-desk');
  await askFromRun(yw.url, yw.memberToken, slip, 'r-first', 'On which paper?');
  await openBoard(page, yw);
  const column = page.getByRole('region', { name: 'Needs you' });
  await expect(column).toContainText(PRINT);

  await page.getByRole('button', { name: 'Show', exact: true }).click();
  await page.getByRole('checkbox', { name: 'Needs you' }).uncheck();
  await page.getByRole('checkbox', { name: 'Checks' }).uncheck();
  await expect(column).toHaveCount(0);
  await page.keyboard.press('ArrowDown');
  await expect(page.getByRole('checkbox', { name: 'Checks' }), 'the keys of the board wait until the list is closed').toBeFocused();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('button', { name: 'Show · 2 hidden' })).toBeFocused();
  await page.reload();
  await expect(link(page, EXPORT)).toBeVisible();
  await expect(column).toHaveCount(0);

  await page.getByRole('button', { name: 'Needs you 1' }).click();
  await expect(column).toContainText(PRINT);
  await page.getByRole('link', { name: 'All', exact: true }).click();
  await page.getByRole('link', { name: 'List', exact: true }).click();
  await expect(page.getByRole('region', { name: 'Needs you' })).toContainText(PRINT);
  await page.getByRole('link', { name: 'Board', exact: true }).click();

  await page.getByRole('button', { name: 'Show · 2 hidden' }).click();
  await page.getByRole('button', { name: 'Show all' }).click();
  await expect(column).toContainText(PRINT);
  for (const name of ['Ready', 'Working', 'Checks', 'Review', 'QA', 'Waiting', 'History']) {
    await page.getByRole('checkbox', { name, exact: true }).uncheck();
  }
  await expect(page.getByRole('checkbox', { name: 'Needs you' }), 'the last one stays').toBeDisabled();
});

test('a new item is asked for from the heading of Ready, and of no other column', async ({ page, yw }) => {
  await seedWidgets(yw);
  await threeReady(yw);
  await openBoard(page, yw);
  await expect(page.getByRole('button', { name: /^Add to/ })).toHaveCount(1);
  await page.getByRole('button', { name: 'Add to Ready' }).click();
  await expect(page.getByRole('dialog', { name: 'New item', exact: true })).toBeVisible();
});
