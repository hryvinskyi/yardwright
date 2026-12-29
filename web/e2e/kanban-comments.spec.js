// @ts-check
/** What a person does with the comments of an item in its window. */

import { expect, test } from './fixtures.js';
import { openItem, part, windowOf } from './item-window.js';
import { seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';

/** The comment that says these words. @param {import('@playwright/test').Locator} sheet @param {string} words */
const comment = (sheet, words) => part(sheet, 'Comments').locator('.msg').filter({ hasText: words });

/** @param {import('@playwright/test').Locator} sheet @param {string} words */
async function write(sheet, words) {
  await sheet.getByLabel('Write a comment').fill(words);
  await sheet.getByRole('button', { name: 'Comment', exact: true }).click();
  await expect(comment(sheet, words)).toBeVisible();
}

test('a person changes and deletes their own comment, and reacts to one of somebody else', async ({ page, browser, yw }) => {
  const { queued } = await seedWidgets(yw);
  await openItem(page, yw, queued);
  const bobs = windowOf(page, 'widgets#3');
  await write(bobs, 'Half up?');

  const other = await browser.newContext();
  const alice = await other.newPage();
  await signIn(alice, yw.url, yw.adminToken);
  await alice.goto(`${yw.url}/ui/kanban/items/${queued}`);
  const alices = windowOf(alice, 'widgets#3');
  const theirs = comment(alices, 'Half up?');
  await expect(theirs.getByRole('button', { name: 'Edit' })).toHaveCount(0);
  await expect(theirs.getByRole('button', { name: 'Delete' })).toHaveCount(0);
  await theirs.getByRole('button', { name: 'React' }).click();
  await theirs.getByRole('button', { name: 'Agree' }).click();
  await expect(theirs.getByRole('button', { name: 'Agree' })).toHaveAttribute('aria-pressed', 'true');

  const given = comment(bobs, 'Half up?').getByRole('button', { name: 'Agree 1 given by alice' });
  await expect(given).toHaveAttribute('aria-pressed', 'false');
  await theirs.getByRole('button', { name: 'Agree' }).click();
  await expect(given).toHaveCount(0);

  await comment(bobs, 'Half up?').getByRole('button', { name: 'Edit' }).click();
  const field = bobs.getByLabel('Change the comment');
  await expect(field).toBeFocused();
  await field.fill('Half up or half even?');
  await bobs.getByRole('button', { name: 'Save' }).click();
  await expect(comment(bobs, 'Half up or half even?')).toContainText('edited');
  await expect(comment(bobs, 'Half up or half even?').getByRole('button', { name: 'Edit' })).toBeFocused();
  await expect(comment(alices, 'Half up or half even?')).toContainText('edited');

  await comment(bobs, 'Half up or half even?').getByRole('button', { name: 'Delete' }).click();
  const asks = page.getByRole('dialog', { name: 'Delete a comment' });
  await expect(asks).toContainText('Half up or half even?');
  await asks.getByRole('button', { name: 'Delete', exact: true }).click();
  await expect(asks).toHaveCount(0);
  for (const sheet of [bobs, alices]) {
    await expect(comment(sheet, 'Half up or half even?')).toHaveCount(0);
    await sheet.getByText('History', { exact: true }).click();
    await expect(sheet.locator('.story')).toContainText('bob deleted a note');
  }
  await other.close();
});

test('a reaction says that it waits until the server answered, and takes the next press then', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  await write(sheet, 'Half up?');
  await comment(sheet, 'Half up?').getByRole('button', { name: 'React' }).click();
  const agree = comment(sheet, 'Half up?').getByRole('button', { name: 'Agree' });

  /** @type {() => void} */
  let answer = () => {};
  const answered = new Promise((resolve) => {
    answer = () => resolve(undefined);
  });
  await page.route('**/reactions/**', async (route) => {
    const response = await route.fetch();
    await answered;
    await route.fulfill({ response });
  }, { times: 1 });
  await agree.click();
  await expect(agree).toHaveAttribute('aria-pressed', 'true');
  await expect(agree).toBeDisabled();
  await expect(agree).toBeFocused();

  answer();
  await agree.click();
  await expect(agree).toHaveAttribute('aria-pressed', 'false');
});

test('a quote is put under what is typed already and shown as a quote, and markup in it does nothing', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  await write(sheet, 'Is it <b>half</b> up?');

  const field = sheet.getByLabel('Write a comment');
  await field.fill('Two things.');
  await comment(sheet, 'Is it').getByRole('button', { name: 'Quote' }).click();
  await expect(field).toBeFocused();
  await expect(field).toHaveValue('Two things.\n\n> Is it <b>half</b> up?\n\n');
  await page.keyboard.type('Yes.');
  await sheet.getByRole('button', { name: 'Comment', exact: true }).click();

  const answer = comment(sheet, 'Two things.');
  await expect(answer.locator('blockquote')).toHaveText('Is it <b>half</b> up?');
  await expect(answer.locator('.msg__body > p')).toHaveText(['Two things.', 'Yes.']);
});

test('a comment changed or deleted in another tab keeps what is typed here and overwrites nothing', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  await write(sheet, 'Half up?');
  const tab = await page.context().newPage();
  await tab.goto(`${yw.url}/ui/kanban/items/${queued}`);
  const there = windowOf(tab, 'widgets#3');
  const change = async (/** @type {string} */ words, /** @type {string} */ into) => {
    await comment(there, words).getByRole('button', { name: 'Edit' }).click();
    await there.getByLabel('Change the comment').fill(into);
    await there.getByRole('button', { name: 'Save' }).click();
    await expect(comment(there, into)).toContainText('edited');
  };

  await comment(sheet, 'Half up?').getByRole('button', { name: 'Edit' }).click();
  const field = sheet.getByLabel('Change the comment');
  await change('Half up?', 'Half up or down?');
  await expect(field, 'a form nobody typed in follows the comment').toHaveValue('Half up or down?');
  await expect(sheet.getByText('It was changed meanwhile.')).toHaveCount(0);
  await field.fill('Half even?');
  await change('Half up or down?', 'Half down?');

  await expect(sheet.getByText('It was changed meanwhile.')).toBeVisible();
  await sheet.getByRole('button', { name: 'Save' }).click();
  await expect(sheet.getByRole('alert').filter({ hasText: 'Read what it says now' })).toBeVisible();
  await expect(field).toHaveValue('Half even?');
  await expect(comment(there, 'Half down?')).toBeVisible();
  await sheet.getByRole('button', { name: 'Save' }).click();
  await expect(comment(there, 'Half even?')).toBeVisible();

  await comment(sheet, 'Half even?').getByRole('button', { name: 'Edit' }).click();
  await field.fill('Half even, as banks do.');
  await comment(there, 'Half even?').getByRole('button', { name: 'Delete' }).click();
  await tab.getByRole('dialog', { name: 'Delete a comment' }).getByRole('button', { name: 'Delete', exact: true }).click();
  await expect(sheet.getByText('This comment was deleted.')).toBeVisible();
  await expect(field).toHaveValue('Half even, as banks do.');
  await expect(sheet.getByRole('button', { name: 'Save' })).toHaveCount(0);
  let sent = 0;
  page.on('request', (request) => {
    sent += request.method() === 'PATCH' ? 1 : 0;
  });
  await field.press('ControlOrMeta+Enter');

  await page.reload();
  const lost = sheet.getByRole('group', { name: 'An unsaved change of a comment' });
  await expect(lost).toContainText('The comment you were changing was deleted.');
  await expect(lost).toContainText('Half even, as banks do.');
  await lost.getByRole('button', { name: 'Put it away' }).click();
  await expect(lost).toHaveCount(0);
  await page.reload();
  await expect(sheet.getByLabel('Write a comment')).toBeVisible();
  await expect(lost).toHaveCount(0);
  expect(sent).toBe(0);
});

test('a change that was saved without an answer is not offered again when the comment was changed since', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  await write(sheet, 'Half up?');
  const field = sheet.getByLabel('Change the comment');
  await comment(sheet, 'Half up?').getByRole('button', { name: 'Edit' }).click();
  await field.fill('Half even?');
  const notes = '**/ui/api/items/*/notes/*';
  await page.route(notes, async (route) => {
    await route.fetch();
    await route.abort();
  });
  await sheet.getByRole('button', { name: 'Save' }).click();
  await expect(comment(sheet, 'Half even?')).toBeVisible();
  await page.unroute(notes);

  await page.reload();
  await expect(comment(sheet, 'Half even?')).toBeVisible();
  const tab = await page.context().newPage();
  await tab.goto(`${yw.url}/ui/kanban/items/${queued}`);
  const there = windowOf(tab, 'widgets#3');
  await comment(there, 'Half even?').getByRole('button', { name: 'Edit' }).click();
  await there.getByLabel('Change the comment').fill('Half down?');
  await there.getByRole('button', { name: 'Save' }).click();
  await expect(comment(sheet, 'Half down?')).toBeVisible();
  await page.reload();
  await expect(comment(sheet, 'Half down?')).toBeVisible();
  await expect(field, 'nothing is left of the change that was made').toHaveCount(0);
  await comment(sheet, 'Half down?').getByRole('button', { name: 'Edit' }).click();
  await expect(field).toHaveValue('Half down?');
});
