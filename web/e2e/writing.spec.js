// @ts-check
/**
 * The buttons and keys that put marks into a text as it is typed, in a real browser: a button and its key do
 * the same, the words stay selected, the focus stays in the field, and one step back takes the marks out
 * again. A press that has no room says so and changes nothing. A description is looked at before it is saved
 * as it is shown after, and one that was begun outlasts a reload until it is saved or cancelled.
 */

import { expect, test } from './fixtures.js';
import { openItem, part, windowOf } from './item-window.js';
import { startRun } from './machine-api.js';
import { seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';
import { describeItem } from './yw-api.js';

/** @typedef {import('@playwright/test').Locator} Locator */
/** @typedef {import('@playwright/test').Page} Page */

const BOLD = 'ControlOrMeta+b';
const BACK = 'ControlOrMeta+z';

/** Goes to a field and selects a part of it, as a person does with the mouse. @param {Locator} field @param {string} words */
const select = (field, words) => field.evaluate((element, sought) => {
  if (element instanceof HTMLTextAreaElement) {
    const at = element.value.indexOf(sought);
    element.focus();
    element.setSelectionRange(at, at + sought.length);
  }
}, words);

/** What is selected in a field. @param {Locator} field */
const selectedIn = (field) => field.evaluate((element) => (element instanceof HTMLTextAreaElement
  ? element.value.slice(element.selectionStart, element.selectionEnd)
  : null));

/** @param {Locator} place @param {string} name */
const mark = (place, name) => place.getByRole('toolbar', { name: 'Formatting' }).getByRole('button', { name, exact: true });

/** The form that changes the description of an item. @param {Locator} sheet */
async function editForm(sheet) {
  await part(sheet, 'Description').getByRole('button', { name: 'Edit' }).click();
  return sheet.locator('form.edit');
}

test('a button and its key put the same marks around the selected words and take them off, one step back at a time', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  const form = part(sheet, 'Comments').locator('form');
  const field = form.getByLabel('Write a comment');
  await field.click();
  await page.keyboard.type('Round it up');
  await select(field, 'it');
  await page.keyboard.press(BOLD);
  await expect(field).toHaveValue('Round **it** up');
  expect(await selectedIn(field)).toBe('it');
  await page.keyboard.press(BACK);
  await expect(field).toHaveValue('Round it up');

  await select(field, 'it');
  await mark(form, 'Bold').click();
  await expect(field).toHaveValue('Round **it** up');
  expect(await selectedIn(field)).toBe('it');
  await expect(field).toBeFocused();
  await mark(form, 'Bold').click();
  await expect(field).toHaveValue('Round it up');
  expect(await selectedIn(field)).toBe('it');
  await page.keyboard.press(BACK);
  await expect(field).toHaveValue('Round **it** up');
  await page.reload();
  await expect(field, 'marks are kept as what was typed').toHaveValue('Round **it** up');

  for (const [name, marked] of /** @type {const} */ ([
    ['Italic', 'Round *it* up'], ['Code', 'Round `it` up'], ['List', '- Round it up'], ['Numbered list', '1. Round it up'],
  ])) {
    await field.fill('Round it up');
    await select(field, 'it');
    await mark(form, name).click();
    await expect(field, name).toHaveValue(marked);
  }
});

test('marks at the caret go with one step back and leave what was typed before them', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await openItem(page, yw, queued);
  const field = windowOf(page, 'widgets#3').getByLabel('Write a comment');
  await field.click();
  await page.keyboard.type('Round ');
  await page.keyboard.press(BOLD);
  await expect(field).toHaveValue('Round ****');
  await page.keyboard.press(BACK);
  await expect(field).toHaveValue('Round ');
  await page.keyboard.press(BOLD);
  await page.keyboard.press(BOLD);
  await expect(field, 'empty marks go with the second press').toHaveValue('Round ');
  await page.keyboard.press(BOLD);
  await page.keyboard.type('up');
  await expect(field).toHaveValue('Round **up**');
});

test('a button reached with the keyboard gives the focus back to its own field', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  await sheet.getByLabel('Write a comment').fill('Half up?');
  await sheet.getByRole('button', { name: 'Comment', exact: true }).click();
  const comment = part(sheet, 'Comments').locator('.msg').filter({ hasText: 'Half up?' });
  await comment.getByRole('button', { name: 'Edit' }).click();
  const field = comment.getByLabel('Change the comment');
  await expect(field).toBeFocused();
  await select(field, 'Half');
  await page.keyboard.press('Tab');
  await expect(field).not.toBeFocused();
  await mark(comment, 'Italic').focus();
  await page.keyboard.press('Enter');
  await expect(field).toHaveValue('*Half* up?');
  await expect(field).toBeFocused();
  await expect(sheet.getByLabel('Write a comment')).toHaveValue('');
});

test('a key does nothing while a letter is composed, held down, or in a field without marks', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  const form = await editForm(sheet);
  const title = form.getByLabel('Title');
  const before = await title.inputValue();
  await title.selectText();
  await page.keyboard.press(BOLD);
  await expect(title).toHaveValue(before);

  const field = form.getByLabel('Description');
  await field.fill('Round it up');
  await select(field, 'it');
  await field.evaluate((element) => {
    const held = /mac/i.test(navigator.platform) ? { metaKey: true } : { ctrlKey: true };
    element.dispatchEvent(new KeyboardEvent('keydown', { key: 'b', code: 'KeyB', bubbles: true, cancelable: true, isComposing: true, ...held }));
  });
  await expect(field).toHaveValue('Round it up');
  await page.keyboard.down('ControlOrMeta');
  await page.keyboard.down('b');
  await page.keyboard.down('b');
  await page.keyboard.up('b');
  await page.keyboard.up('ControlOrMeta');
  await expect(field, 'a key that is held is pressed once').toHaveValue('Round **it** up');
});

test('marks that do not fit change nothing and say by how much, and marks of a text that is too long come off whole', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  const run = 'r-0123456789ab';
  await startRun(yw.url, yw.adminToken, queued, 'alice-laptop', run)
    .then((report) => report({ state: 'implementing' }));
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${queued}/runs/${run}`);
  const form = page.getByRole('group', { name: 'Tell the agent' });
  const field = form.getByLabel('Tell the agent something');
  const longest = Number(await field.getAttribute('maxlength'));
  const full = `${'w'.repeat(longest - 4)} it`;
  await field.fill(full);
  await select(field, 'it');
  await page.keyboard.press(BOLD);
  const refusal = form.getByText('No room for that here');
  await expect(refusal).toHaveText('No room for that here: 3 characters too many.');
  await expect(field).toHaveValue(full);
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('Backspace');
  await expect(refusal, 'it goes with the next change').toHaveCount(0);
  await page.keyboard.press('Backspace');
  await select(field, 'www');
  await page.keyboard.press(BOLD);
  await expect(refusal).toHaveText('No room for that here: 1 character too many.');

  // A text kept from before can be longer than the field takes by now.
  await field.evaluate((element, words) => {
    if (element instanceof HTMLTextAreaElement) {
      element.value = `**${words}** and more`;
      element.focus();
      element.setSelectionRange(2, 2 + words.length);
    }
  }, 'w'.repeat(longest));
  await page.keyboard.press(BOLD);
  expect((await field.inputValue()).length, 'the browser cuts none of the words').toBe(longest + ' and more'.length);
});

test('a description is looked at as it is shown once it is saved, and the text comes back as it was left', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  const text = ['', '## Rows', 'They are **exact**, see [docs](https://example.com/a).', 'Rates: https://example.com/a*b*c.', '', '- one', '  - and its lines', '', '```', 'round(total);', '```', ''].join('\n');
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  const form = await editForm(sheet);
  const field = form.getByLabel('Description');
  const preview = form.getByRole('button', { name: 'Preview' });
  await preview.click();
  await expect(form.getByText('Nothing to show yet.')).toBeVisible();
  await expect(preview).toHaveAttribute('aria-pressed', 'true');
  await form.getByRole('button', { name: 'Write', exact: true }).click();

  await field.click();
  await field.fill(text);
  await select(field, 'exact');
  const size = await field.boundingBox();
  await preview.click();
  const looked = form.getByRole('group', { name: 'Preview' });
  await expect(looked.locator('strong')).toHaveText('exact');
  await expect(looked.getByRole('link', { name: 'docs' })).toHaveAttribute('target', '_blank');
  await expect(looked.getByRole('link', { name: 'https://example.com/a*b*c', exact: true })).toHaveAttribute('href', 'https://example.com/a*b*c');
  expect(await looked.boundingBox(), 'nothing moves').toEqual(size);
  await expect(field).toBeHidden();
  await expect(mark(form, 'Bold')).toBeDisabled();
  await form.getByRole('button', { name: 'Write', exact: true }).click();
  await expect(looked).toHaveCount(0);
  await expect(field).toBeFocused();
  expect(await selectedIn(field)).toBe('exact');
  await page.keyboard.press(BOLD);
  await preview.click();
  await expect(looked.locator('.fmt')).toBeVisible();
  await expect(looked.locator('strong')).toHaveCount(0);
  await page.evaluate(() => document.execCommand('undo'));
  await expect(looked.locator('strong'), 'a step back is seen at once').toHaveText('exact');
  await expect(field).toHaveValue(text);
  const drawn = await looked.locator('.fmt').innerHTML();
  await form.getByLabel('Why').fill('Support asks');
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(form).toHaveCount(0);
  const shown = part(sheet, 'Description').locator('.fmt');
  await expect(shown.locator('strong')).toHaveText('exact');
  expect(await shown.innerHTML()).toBe(drawn);
});

test('a new item is described with marks and looked at in its form', async ({ page, yw }) => {
  await seedWidgets(yw);
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/kanban`);
  await page.getByRole('button', { name: 'New item' }).click();
  const form = page.getByRole('dialog', { name: 'New item' });
  await form.getByLabel('Title').fill('Weigh a parcel');
  const field = form.getByLabel('What has to be true');
  await field.click();
  await page.keyboard.type('It is weighed');
  await mark(form, 'List').click();
  await form.getByRole('button', { name: 'Preview' }).click();
  await expect(form.locator('.fmt li')).toHaveText('It is weighed');
  await form.getByRole('button', { name: 'Create' }).click();
  await expect(form).toHaveCount(0);
  await page.getByRole('link', { name: 'Weigh a parcel' }).click();
  await expect(page.locator('.sheet .fmt li')).toHaveText('It is weighed');
});

test('a description that was begun is there after a reload, until it is saved or cancelled', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await describeItem(yw.url, yw.memberToken, queued, 'By name');
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  const shown = part(sheet, 'Description').locator('.fmt');
  const form = await editForm(sheet);
  await form.getByLabel('Description').fill('By name and by number');
  await page.reload();
  await expect(form.getByLabel('Description')).toHaveValue('By name and by number');
  await form.getByLabel('Why').fill('Support asks');
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(shown).toHaveText('By name and by number');
  await page.reload();
  await expect(shown).toHaveText('By name and by number');
  await expect(form).toHaveCount(0);

  await editForm(sheet);
  await form.getByLabel('Description').fill('By phone');
  await form.getByRole('button', { name: 'Cancel' }).click();
  await page.reload();
  await expect(shown).toHaveText('By name and by number');
  await expect(form).toHaveCount(0);
});

test('the list of the keys has those of the marks where a field takes them', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await openItem(page, yw, queued);
  const keys = page.getByRole('dialog', { name: 'Keys' });
  const bold = keys.locator('dl > div').filter({ hasText: 'Bold' });
  const showKeys = async () => {
    await page.keyboard.press('ControlOrMeta+k');
    await page.keyboard.type('Show the keys');
    await page.keyboard.press('Enter');
    await expect(keys.getByText('Send a comment')).toBeVisible();
  };
  await expect(windowOf(page, 'widgets#3').getByLabel('Write a comment')).toBeVisible();
  await showKeys();
  await expect(bold.locator('kbd')).toHaveText(/^(⌘|Ctrl) B$/);
  await page.goto(`${yw.url}/ui/kanban`);
  await expect(page.getByRole('button', { name: 'New item' })).toBeVisible();
  await showKeys();
  await expect(bold).toHaveCount(0);
});
