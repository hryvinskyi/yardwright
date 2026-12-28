// @ts-check
/**
 * The window of an item and the items around it, in a real browser against the real server: an item
 * is made part of another, and both windows show it; a subtask is written down in the window of its
 * item and stands in its list without a reload; subtasks are moved past one another there, and the focus
 * goes with the one moved; what an item waits for is recorded and taken back;
 * two items are linked, and one that is the same work as another is closed after the form said which;
 * and an item that relates to nothing shows no empty parts.
 */

import { expect, test } from './fixtures.js';
import { openItem, part, windowOf } from './item-window.js';
import { seedWidgets } from './seed.js';
import { claimFrom, completeItem, importItems, putUnder } from './yw-api.js';

/** Two items that nobody holds. @param {import('./server-process.js').RunningServer} yw */
async function twoItems(yw) {
  await seedWidgets(yw);
  const [checkout = 0, tax = 0] = await importItems(yw.url, yw.adminToken, [
    { ref: 'gh:acme/widgets#4', title: 'Rework the checkout' },
    { ref: 'gh:acme/widgets#5', title: 'Round the tax' },
  ]);
  return { checkout, tax };
}

test('an item is made part of another, shows in both windows, and is taken out again', async ({ page, yw }) => {
  const { tax } = await twoItems(yw);
  await openItem(page, yw, tax);
  const child = windowOf(page, 'widgets#5');
  await expect(part(child, 'Subtasks'), 'nothing relates to it yet').toHaveCount(0);

  await child.getByRole('button', { name: 'Make it part of…' }).click();
  const form = page.getByRole('dialog', { name: 'Make widgets#5 part of another item' });
  await expect(form.getByRole('button', { name: 'Make it part' })).toHaveAttribute('aria-disabled', 'true');
  await form.getByLabel('Which item').fill('widgets#4');
  await expect(form.getByLabel('Which item')).toHaveAccessibleDescription('widgets#4 Rework the checkout');
  await form.getByLabel('Why').fill('One release');
  await form.getByRole('button', { name: 'Make it part' }).click();

  await expect(form).toBeHidden();
  await expect(child.locator('.item-facts')).toContainText('Part of');
  await child.getByText('History', { exact: true }).click();
  await expect(child.locator('.story')).toContainText('bob');
  await expect(child.locator('.story')).toContainText('One release');
  await child.locator('.item-facts').getByRole('link', { name: 'widgets#4', exact: true }).click();

  const parent = windowOf(page, 'widgets#4');
  const row = part(parent, 'Subtasks').getByRole('listitem').filter({ hasText: 'Round the tax' });
  await expect(row).toContainText('Open');
  await expect(part(parent, 'Subtasks')).toContainText('0 of 1 done');
  await row.getByRole('button', { name: 'Take widgets#5 out' }).click();
  const out = page.getByRole('dialog', { name: 'Take widgets#5 out' });
  await expect(out).toContainText('no longer part of widgets#4');
  await out.getByLabel('Why').fill('On its own');
  await out.getByRole('button', { name: 'Take it out' }).click();
  await expect(out).toBeHidden();
  await expect(part(parent, 'Subtasks')).toHaveCount(0);
  await expect(parent.locator(':focus'), 'the focus stays in the window').toHaveCount(1);
});

test('an item that another member put elsewhere meanwhile is not taken out of its new place', async ({ page, yw }) => {
  const { checkout, tax } = await twoItems(yw);
  const [release = 0] = await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#6', title: 'Spring release' }]);
  await putUnder(yw.url, yw.adminToken, tax, checkout);
  await openItem(page, yw, tax);
  await windowOf(page, 'widgets#5').getByRole('button', { name: 'Take it out…' }).click();
  const out = page.getByRole('dialog', { name: 'Take widgets#5 out' });
  await expect(out).toContainText('no longer part of widgets#4');

  await putUnder(yw.url, yw.adminToken, tax, release);
  await expect(out.getByRole('status')).toHaveText('It is not part of that item any more.');
  await expect(out.getByRole('button', { name: 'Take it out' })).toHaveAttribute('aria-disabled', 'true');
});

test('a window keeps the focus when another member takes away the row that had it', async ({ page, yw }) => {
  const { checkout, tax } = await twoItems(yw);
  await putUnder(yw.url, yw.adminToken, tax, checkout);
  await openItem(page, yw, checkout);
  const sheet = windowOf(page, 'widgets#4');
  await sheet.getByRole('button', { name: 'Take widgets#5 out' }).focus();
  await putUnder(yw.url, yw.adminToken, tax, null);
  await expect(part(sheet, 'Subtasks')).toHaveCount(0);
  await expect(sheet.getByRole('heading', { name: 'Rework the checkout' })).toBeFocused();
});

test('a subtask is moved past the next one that is not finished, and the focus goes with it', async ({ page, yw }) => {
  const { checkout } = await twoItems(yw);
  const [first = 0, over = 0, ...others] = await importItems(yw.url, yw.adminToken, ['Ask for the postcode', 'Drop the old form', 'Show the total', 'Send the receipt'].map((title, at) => ({ ref: `gh:acme/widgets#${at + 6}`, title })));
  for (const one of [first, over, ...others]) {
    await putUnder(yw.url, yw.adminToken, one, checkout);
  }
  await claimFrom(yw.url, yw.memberToken, over, 'bob-desk');
  await completeItem(yw.url, yw.memberToken, over);
  await openItem(page, yw, checkout);
  const sheet = windowOf(page, 'widgets#4');
  const rows = part(sheet, 'Subtasks').getByRole('listitem');
  await expect(rows).toHaveText([/postcode/, /old form/, /total/, /receipt/]);
  await expect(rows.nth(1).getByRole('button', { name: /^(Earlier|Later)/ }), 'a finished one stays where it is').toHaveCount(0);
  await expect(rows.first().getByRole('button', { name: /^Earlier/ })).toHaveCount(0);

  await rows.first().getByRole('button', { name: 'Later in the queue: widgets#6' }).click();
  await expect(rows).toHaveText([/old form/, /total/, /postcode/, /receipt/]);
  await expect(sheet.getByRole('status').filter({ hasText: 'widgets#6 is now after widgets#8 in the queue.' })).toBeVisible();
  const later = rows.nth(2).getByRole('button', { name: /^Later/ });
  await expect(later).toBeFocused();
  await expect(later, 'the move before it is read back').not.toHaveAttribute('aria-disabled');
  await later.press('Enter');
  await expect(rows).toHaveText([/old form/, /total/, /receipt/, /postcode/]);
  await expect(rows.last().getByRole('button', { name: /^Later/ })).toHaveCount(0);
  await expect(rows.last().getByRole('button', { name: /^Earlier/ })).toBeFocused();
});

test('a move that was refused does not take the focus later, when another member changes the subtasks', async ({ page, yw }) => {
  const { checkout, tax } = await twoItems(yw);
  const [postcode = 0, total = 0] = await importItems(yw.url, yw.adminToken, [
    { ref: 'gh:acme/widgets#6', title: 'Ask for the postcode' },
    { ref: 'gh:acme/widgets#7', title: 'Show the total' },
  ]);
  for (const one of [tax, postcode, total]) {
    await putUnder(yw.url, yw.adminToken, one, checkout);
  }
  await openItem(page, yw, checkout);
  const sheet = windowOf(page, 'widgets#4');
  await page.route('**/ui/api/items/*/move', (route) => route.abort());
  await sheet.getByRole('button', { name: 'Later in the queue: widgets#5' }).click();
  await expect(sheet.getByRole('status').filter({ hasText: /answer/ })).toBeVisible();

  await sheet.getByRole('button', { name: 'Take widgets#6 out' }).focus();
  await putUnder(yw.url, yw.adminToken, postcode, null);
  await expect(part(sheet, 'Subtasks').getByRole('listitem')).toHaveCount(2);
  await expect(sheet.getByRole('heading', { name: 'Rework the checkout' })).toBeFocused();
});

test('a subtask written down in the window of its item stands in its list without a reload', async ({ page, yw }) => {
  const { checkout } = await twoItems(yw);
  await openItem(page, yw, checkout);
  const sheet = windowOf(page, 'widgets#4');
  await sheet.getByRole('button', { name: 'Add a subtask…' }).click();
  const form = page.getByRole('dialog', { name: 'New subtask' });
  await expect(form).toContainText('Part of widgets#4 Rework the checkout');
  await form.getByLabel('Title').fill('Ask for the postcode first');
  await form.getByRole('button', { name: 'Create' }).click();

  await expect(form).toBeHidden();
  await expect(part(sheet, 'Subtasks').getByRole('listitem')).toHaveText([/Ask for the postcode first/]);
  await expect(page.getByRole('status').filter({ hasText: 'is created as part of widgets#4' })).toBeVisible();
});

test('what an item waits for is recorded in its window and taken back', async ({ page, yw }) => {
  const { checkout, tax } = await twoItems(yw);
  await openItem(page, yw, checkout);
  const sheet = windowOf(page, 'widgets#4');
  await sheet.getByRole('button', { name: 'Say what it waits for…' }).click();
  const form = page.getByRole('dialog', { name: 'Say what widgets#4 waits for' });
  await form.getByLabel('Which item').fill(`#${tax}`);
  await form.getByRole('button', { name: 'Add it' }).click();

  const row = part(sheet, 'Waits for').getByRole('listitem').filter({ hasText: 'Round the tax' });
  await expect(row, 'it is named once').toHaveCount(1);
  await expect(sheet.locator('.sheet__top')).toContainText('Waiting');
  await row.getByRole('link', { name: 'widgets#5', exact: true }).click();
  await expect(part(windowOf(page, 'widgets#5'), 'Holds back')).toContainText('Rework the checkout');
  await page.goBack();

  await row.getByRole('button', { name: 'Stop waiting for widgets#5' }).click();
  await page.getByRole('dialog', { name: 'Stop waiting' }).getByRole('button', { name: 'Stop waiting' }).click();
  await expect(part(sheet, 'Waits for')).toHaveCount(0);
  await expect(sheet.locator('.sheet__top')).toContainText('Ready');
});

test('a link is recorded and taken back, and the same work closes the item its form named', async ({ page, yw }) => {
  const { checkout } = await twoItems(yw);
  await openItem(page, yw, checkout);
  const sheet = windowOf(page, 'widgets#4');
  const linked = page.getByRole('dialog', { name: 'Link widgets#4 to another item' });
  await sheet.getByRole('button', { name: 'Link it…' }).click();
  await linked.getByLabel('Which item').fill('widgets#5');
  await linked.getByLabel('How they relate').selectOption('It is a sibling of that item');
  await linked.getByRole('button', { name: 'Link them' }).click();
  const row = part(sheet, 'Links').getByRole('listitem');
  await expect(row).toContainText('Sibling of');
  await expect(row).toContainText('Round the tax');

  await row.getByRole('button', { name: 'Take back the link to widgets#5' }).click();
  const back = page.getByRole('dialog', { name: 'Take back a link' });
  await back.getByLabel('Why').fill('They have nothing in common');
  await back.getByRole('button', { name: 'Take it back' }).click();
  await expect(part(sheet, 'Links')).toHaveCount(0);

  await sheet.getByRole('button', { name: 'Link it…' }).click();
  await linked.getByLabel('Which item').fill('widgets#5');
  await linked.getByLabel('How they relate').selectOption('It is the same work as that item');
  await expect(linked).toContainText('This closes widgets#5 Round the tax');
  await linked.getByRole('button', { name: 'Link them' }).click();
  await expect(page.getByRole('status').filter({ hasText: 'is closed: it is the same work as widgets#4' })).toBeVisible();
  await expect(part(sheet, 'Links')).toContainText('Same work as');
  await expect(part(sheet, 'Links').getByRole('button'), 'what closed an item is not taken back').toHaveCount(0);
});
