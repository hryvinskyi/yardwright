// @ts-check
/**
 * What the window and the menus of an item offer beside moving it, in a real browser against the real
 * server: a new item filled in from another, which creates nothing by itself and leaves the text of a
 * new item alone; the pull request of one's own work, recorded and taken back; a message to whoever
 * holds the item; none of it in a project that can only be read; and all of it on a phone. The window
 * tells what the change of a run is about, as plain text. A change of the description overwrites nothing
 * its person did not see.
 */

import { endSessions } from './end-session.js';
import { expect, test } from './fixtures.js';
import { holdBack } from './hold-back.js';
import { openItem, part, windowOf } from './item-window.js';
import { runOn } from './machine-api.js';
import { moveProjects } from './move-project.js';
import { TITLES, seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';
import { claimFrom, describeItem, foundFor, importItems, putUnder } from './yw-api.js';

/** The story of the change that is on bob's pull request in the seeded project. @type {import('./machine-api.js').RunStory} */
const STORY = {
  title: 'Refund a charge once',
  why: 'A second click paid <b>twice</b>, see https://example.com/refunds and widgets#1.',
  changes: ['A charge is refunded once.', 'The page says when it was.'],
  checks: ['tests', 'lint'],
  pull: 'acme/widgets#12',
  shared: false,
};

/** The card of an item. @param {import('@playwright/test').Page} page @param {string} title */
const card = (page, title) => page.getByRole('article').filter({ hasText: title });

test('a copy is filled in from its item, asks how the two relate, and leaves the text of a new item alone', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await describeItem(yw.url, yw.adminToken, seeded.queued, 'By name and by number');
  await expect
    .poll(() => foundFor(yw.url, yw.adminToken, 'number'), { message: 'the item is not in the search index yet' })
    .toContain(TITLES.queued);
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

  endSessions(yw.database);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/inbox`);
  await page.getByRole('link', { name: new RegExp(TITLES.working) }).first().click();
  await expect(page.locator('main')).toContainText('Do you round half up?');
  await expect(page.locator('main').getByRole('link', { name: 'widgets#1' }).first()).toBeVisible();
});

test('a project that can only be read shows the item and offers to change nothing', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const parts = await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#4', title: 'Export orders' }, { ref: 'gh:acme/widgets#5', title: 'Round the tax' }]);
  for (const one of parts) {
    await putUnder(yw.url, yw.adminToken, one, seeded.review);
  }
  moveProjects(yw.database);
  await openItem(page, yw, seeded.review);
  const sheet = windowOf(page, 'widgets#2');
  await expect(part(sheet, 'Pull requests')).toContainText('widgets#12');
  await expect(part(sheet, 'Subtasks').getByRole('listitem')).toHaveCount(2);
  await expect(sheet.getByRole('button')).toHaveText(['Copy link', '×']);
  await sheet.getByRole('button', { name: 'Close' }).click();
  await page.getByRole('link', { name: 'List', exact: true }).click();
  await expect(page.getByRole('link', { name: 'Export orders' })).toBeVisible();
  await expect(page.getByRole('button', { name: /^Actions for/ })).toHaveCount(0);
  await page.getByLabel('Order the cards').selectOption('Title A to Z');
  await expect(page.getByRole('button', { name: 'Show', exact: true })).toBeVisible();
  await page.getByRole('searchbox', { name: 'Find a card' }).fill('orders');
  await expect(page.locator('[data-card]')).toHaveText([/Export orders/]);

  await page.getByRole('link', { name: 'Export orders' }).focus();
  await page.keyboard.press('ControlOrMeta+k');
  const does = page.getByRole('dialog', { name: 'Search, or do something' }).getByRole('option');
  await expect(does.filter({ hasText: 'Go to Inbox' })).toHaveCount(1);
  await expect(does.filter({ hasText: 'New item' })).toHaveCount(0);
  await expect(does.filter({ hasText: 'Export orders' })).toHaveCount(0);
});

test('the holder reads what their change is about above its run, and opens its pull request from there', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await runOn(yw.url, yw.memberToken, seeded.review, 'r-00000000000b')({ state: 'waiting_for_person', story: STORY });
  await openItem(page, yw, seeded.review);
  const change = part(windowOf(page, 'widgets#2'), 'Change');
  await expect(change).toContainText(STORY.title);
  await expect(change.getByRole('term')).toHaveText(['Why', 'What changed', 'Checked', 'Pull request']);
  await expect(change.getByRole('definition').first()).toHaveText(STORY.why ?? '');
  await expect(change.getByRole('listitem')).toHaveText(STORY.changes);
  await expect(change.getByRole('definition').nth(2)).toHaveText('tests, lint');
  await expect(change.getByRole('definition').last()).toHaveText(/^widgets#12\s*open$/);
  await expect(change.getByRole('link')).toHaveText(['widgets#12']);
  await expect(change.getByRole('link')).toHaveAttribute('href', 'https://github.com/acme/widgets/pull/12');
  await expect(change).toContainText('Only you see this.');
});

test('the newest story stands above the runs, and an earlier one is folded in the row of its run', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const earlier = { ...STORY, title: 'Refund by hand', shared: true };
  await runOn(yw.url, yw.memberToken, seeded.review, 'r-00000000000a')({ state: 'rejected', story: earlier });
  await runOn(yw.url, yw.memberToken, seeded.review, 'r-00000000000b')({ state: 'waiting_for_person', story: { ...STORY, shared: true } });
  await openItem(page, yw, seeded.review);
  const sheet = windowOf(page, 'widgets#2');
  await expect(part(sheet, 'Change')).toContainText(STORY.title);
  await expect(part(sheet, 'Change')).not.toContainText('Only you see this.');
  const runs = part(sheet, 'Run');
  await runs.getByText('1 earlier run').click();
  await expect(runs.getByText('Refund by hand')).toBeHidden();
  await runs.getByText('What it changed').click();
  await expect(runs.getByText('Refund by hand')).toBeVisible();
  await expect(runs).not.toContainText(STORY.title);
});

/** Presses Save, and waits for how the server answers. @param {import('@playwright/test').Page} page @param {import('@playwright/test').Locator} form */
async function save(page, form) {
  const answer = page.waitForResponse((response) => response.request().method() === 'PATCH');
  await form.getByRole('button', { name: 'Save' }).click();
  return (await answer).status();
}

test('a description somebody changed meanwhile is shown beside what was typed, and only the save after that takes its place', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  const describe = (/** @type {string} */ words) => describeItem(yw.url, yw.adminToken, queued, words);
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  const shown = part(sheet, 'Description');
  const form = sheet.locator('form.edit');
  const field = form.getByLabel('Description');
  const meanwhile = form.getByText('It was changed meanwhile.');
  const says = form.getByRole('group', { name: 'What it says now' });

  await shown.getByRole('button', { name: 'Edit' }).click();
  await form.getByLabel('Title').fill('Find an invoice');
  await form.getByLabel('Why').fill('Support asks');
  const read = page.waitForResponse(async (response) => response.url().endsWith(`/ui/api/kanban/items/${queued}`) && (await response.text()).includes('Half up.'));
  await describe('Half up.');
  await read;
  await expect(meanwhile, 'it is nothing to a person who only changes the title').toHaveCount(0);
  expect(await save(page, form)).toBe(200);
  await expect(shown.locator('.fmt')).toHaveText('Half up.');

  await shown.getByRole('button', { name: 'Edit' }).click();
  await field.fill('Half even.');
  await form.getByLabel('Why').fill('As banks do');
  const answer = await holdBack(page, '**/ui/api/kanban/items/*');
  await describe('Half down.');
  expect(await save(page, form)).toBe(409);
  await expect(form.getByRole('alert')).toHaveText('The description was changed after you began. Read what it says now, then save again.');
  expect(await save(page, form), 'what it says now was not shown yet').toBe(409);
  answer();
  await expect(says).toHaveText('Half down.');
  await expect(field).toHaveValue('Half even.');

  await page.reload();
  await expect(meanwhile).toBeVisible();
  await expect(says).toHaveText('Half down.');
  await expect(field).toHaveValue('Half even.');
  await expect(form.getByText('You typed this earlier. It is not saved yet.')).toBeVisible();
  expect(await save(page, form)).toBe(409);
  await describe('');
  await expect(form.getByText('It was changed meanwhile. Now it has no description.')).toBeVisible();
  // The mark at the start is a blank to the browser and none to the server.
  await describe('\uFEFFHalf down, to the cent.');
  await expect(says, 'the person saves over what they see').toContainText('to the cent');
  expect(await save(page, form)).toBe(200);
  await expect(form).toHaveCount(0);
  await expect(shown.locator('.fmt')).toHaveText('Half even.');
});

test('the first description of an item takes the place of nobody else’s, after a reload too', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  const form = sheet.locator('form.edit');
  await part(sheet, 'Description').getByRole('button', { name: 'Edit' }).click();
  await form.getByLabel('Description').fill('Half even.');
  await form.getByLabel('Why').fill('As banks do');
  await describeItem(yw.url, yw.adminToken, queued, 'Half up.');
  await page.reload();
  await expect(form.getByLabel('Description')).toHaveValue('Half even.');
  await expect(form.getByRole('group', { name: 'What it says now' })).toHaveText('Half up.');
  expect(await save(page, form)).toBe(409);
});

test('a description longer than its field takes is opened whole and does not stop a change of the title', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  const longest = '🙂'.repeat(8000);
  await describeItem(yw.url, yw.adminToken, queued, longest);
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  const form = sheet.locator('form.edit');
  await part(sheet, 'Description').getByRole('button', { name: 'Edit' }).click();
  const field = form.getByLabel('Description');
  await expect(field).toHaveAttribute('maxlength', '8000');
  expect(await field.inputValue()).toBe(longest);
  await form.getByLabel('Title').fill('Find an invoice');
  await form.getByLabel('Why').fill('Shorter');
  expect(await save(page, form)).toBe(200);
  await expect(sheet.getByRole('heading', { name: 'Find an invoice' })).toBeVisible();
});

test('on a phone the window of an item does not scroll sideways, and its forms take the whole screen', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const word = 'w'.repeat(150);
  const story = { ...STORY, title: word, why: word, changes: [word], checks: [word.slice(0, 100)] };
  await runOn(yw.url, yw.memberToken, seeded.review, 'r-00000000000b')({ state: 'waiting_for_person', story });
  await page.setViewportSize({ width: 390, height: 844 });
  await openItem(page, yw, seeded.review);
  await expect(part(windowOf(page, 'widgets#2'), 'Change')).toBeVisible();
  await windowOf(page, 'widgets#2').getByRole('button', { name: 'Add a subtask…' }).click();
  const form = page.getByRole('dialog', { name: 'New subtask' });
  await expect(form).toBeVisible();
  expect(await form.boundingBox()).toEqual({ x: 0, y: 0, width: 390, height: 844 });
  await page.keyboard.press('Escape');
  const wide = await page.locator('.sheet, .sheet__body').evaluateAll((all) => all.some((one) => one.scrollWidth > one.clientWidth));
  expect(wide).toBe(false);
});
