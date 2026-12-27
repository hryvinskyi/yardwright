// @ts-check
/**
 * Files on an item and its comments, in a real browser against the real server: how they come — picked,
 * dropped, pasted, with a comment, with a new item — how each is shown, and how one is removed.
 */

import { readFile } from 'node:fs/promises';

import { expect, test } from './fixtures.js';
import { openItem, part, windowOf } from './item-window.js';
import { expectSameDocument, markDocument } from './same-document.js';
import { seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';
import { attachFile } from './yw-api.js';

/** @typedef {import('@playwright/test').Page} Page */
/** @typedef {import('@playwright/test').Locator} Locator */

/** A picture of one dot. */
const DOT = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64');

/** @param {string} name @param {Buffer | string} content @param {string} [mimeType] */
const file = (name, content, mimeType = 'image/png') => ({ name, mimeType, buffer: Buffer.from(content) });

/** The file of this name in a place. @param {Locator} place @param {string} name */
const card = (place, name) => place.getByRole('button', { name: new RegExp(`^${name.replace('.', '\\.')} \\d`) });

/** @param {Page} page */
const viewer = (page) => page.locator('dialog.viewer');

/**
 * Gives files to an element as a drop on it or a paste into it would.
 * @param {Locator} target
 * @param {'drop' | 'paste'} way
 * @param {{ files?: string[], text?: string }} given the names of pictures, and a text beside them
 * @returns {Promise<boolean>} whether the page kept the browser from doing its own thing
 */
const give = (target, way, { files = [], text = '' }) => target.evaluate((element, [way, dot, names, words]) => {
  const bytes = Uint8Array.from(atob(dot), (character) => character.charCodeAt(0));
  const data = new DataTransfer();
  names.forEach((name) => data.items.add(new File([bytes], name, { type: 'image/png' })));
  if (words !== '') {
    data.setData('text/plain', words);
  }
  const event = way === 'paste'
    ? new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true })
    : new DragEvent('drop', { dataTransfer: data, bubbles: true, cancelable: true });
  if (way === 'drop') {
    element.dispatchEvent(new DragEvent('dragover', { dataTransfer: data, bubbles: true, cancelable: true }));
  }
  return !element.dispatchEvent(event);
}, /** @type {const} */ ([way, DOT.toString('base64'), files, text]));

test('a file is dropped, pasted or picked into an item, and everybody who looks at it sees it', async ({ page, browser, yw }) => {
  const { queued } = await seedWidgets(yw);
  const other = await browser.newContext();
  const alice = await other.newPage();
  await signIn(alice, yw.url, yw.adminToken);
  await alice.goto(`${yw.url}/ui/kanban/items/${queued}`);
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  const files = part(sheet, 'Files');
  await sheet.getByLabel('Write a comment').fill('Half up?');
  await markDocument(page);

  expect(await give(files, 'drop', { files: ['dropped.png'] })).toBe(true);
  await expect(card(files, 'dropped.png')).toBeVisible();
  expect(await give(sheet.getByRole('heading', { level: 2 }), 'paste', { files: ['image.png'] })).toBe(true);
  await expect(card(files, 'pasted-[0-9-]+.png')).toBeVisible();
  const picking = page.waitForEvent('filechooser');
  await files.getByRole('button', { name: 'Add files' }).click();
  await (await picking).setFiles([file('film.mov', Buffer.alloc(10 * 1024 * 1024 + 1)), file('sheet.csv', '8812;49.00', 'text/csv')]);
  await expect(files.getByText('film.mov is larger than 10 MB.')).toBeVisible();
  await expect(card(files, 'sheet.csv')).toBeVisible();

  const theirs = part(windowOf(alice, 'widgets#3'), 'Files');
  await expect(theirs.getByRole('listitem')).toHaveCount(3);
  await sheet.getByText('History').click();
  await expect(sheet.locator('.story')).toContainText('sheet.csv');

  expect(await give(sheet.getByText('History'), 'drop', { files: ['beside.png'] }), 'a drop beside opens nothing').toBe(true);
  await expect(sheet.getByLabel('Write a comment')).toHaveValue('Half up?');
  await expect(files.getByRole('listitem')).toHaveCount(3);
  await expectSameDocument(page);
  await other.close();
});

test('closing the picker without a choice leaves the window open', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  await part(sheet, 'Files').locator('input[type="file"]').evaluate((field) => field.dispatchEvent(new Event('cancel', { bubbles: true })));
  await expect(sheet).toBeVisible();
  await expect(page).toHaveURL(new RegExp(`/items/${queued}$`));
});

test('a picture opens large, the arrows go to its neighbours, and Escape gives the focus back to the file', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  for (const [name, content] of /** @type {const} */ ([['before.png', DOT], ['log.txt', 'order 8812 <b>49.00</b>'], ['build.zip', 'PK\0\u0001']])) {
    await attachFile(yw.url, yw.memberToken, queued, name, content);
  }
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  const files = part(sheet, 'Files');
  await card(files, 'before.png').click();
  const large = viewer(page);
  await expect(large.getByRole('img', { name: 'before.png' })).toBeVisible();
  await expect.poll(() => large.getByRole('img').evaluate((image) => image instanceof HTMLImageElement && image.naturalWidth)).toBe(1);

  await page.keyboard.press('ArrowRight');
  await expect(large.locator('pre')).toHaveText('order 8812 <b>49.00</b>');
  await page.keyboard.press('ArrowRight');
  await expect(large).toContainText('Download it to look inside.');
  const saving = page.waitForEvent('download');
  await large.getByRole('link', { name: 'Download' }).click();
  const saved = await saving;
  expect(saved.suggestedFilename()).toBe('build.zip');
  expect((await readFile(await saved.path())).toString()).toBe('PK\0\u0001');
  await page.keyboard.press('ArrowRight');
  await expect(large.getByRole('img', { name: 'before.png' })).toBeVisible();
  await page.keyboard.press('ArrowLeft');
  await expect(large.locator('b')).toHaveText('build.zip');

  await page.keyboard.press('Escape');
  await expect(large).toHaveCount(0);
  await expect(sheet).toBeVisible();
  await expect(card(files, 'build.zip')).toBeFocused();
});

test('a small picture that does not come is shown by the ending of its name', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await attachFile(yw.url, yw.memberToken, queued, 'before.png', DOT);
  await page.route('**/ui/files/**', (route) => route.fulfill({ status: 503, body: '' }));
  await openItem(page, yw, queued);
  const small = card(part(windowOf(page, 'widgets#3'), 'Files'), 'before.png');
  await expect(small.locator('.filecard__kind')).toHaveText('png');
  await expect(small.locator('img')).toHaveCount(0);
});

test('a page somebody attached is saved, not run, at the address of the service', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  const script = '<script>document.title = "ran"; localStorage.setItem("ran", "yes")</script>';
  const id = await attachFile(yw.url, yw.memberToken, queued, 'evil.html', `<!doctype html>${script}`);
  await openItem(page, yw, queued);
  const saving = page.waitForEvent('download');
  await page.evaluate((href) => { window.location.href = href; }, `/ui/files/${queued}/${id}`);
  expect((await saving).suggestedFilename()).toBe('evil.html');
  expect(await page.evaluate(() => localStorage.getItem('ran'))).toBeNull();
});

test('only who added a file, or an admin, removes it; the form asks first, and the file goes from every window', async ({ page, browser, yw }) => {
  const { queued } = await seedWidgets(yw);
  await attachFile(yw.url, yw.memberToken, queued, 'bobs.png', DOT);
  await attachFile(yw.url, yw.adminToken, queued, 'alices.png', DOT);
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  const files = part(sheet, 'Files');
  await card(files, 'alices.png').click();
  await expect(viewer(page).getByRole('link', { name: 'Download' })).toBeVisible();
  await expect(viewer(page).getByRole('button', { name: 'Remove…' })).toHaveCount(0);

  const other = await browser.newContext();
  const alice = await other.newPage();
  await signIn(alice, yw.url, yw.adminToken);
  await alice.goto(`${yw.url}/ui/kanban/items/${queued}`);
  const theirs = part(windowOf(alice, 'widgets#3'), 'Files');
  await card(theirs, 'bobs.png').click();
  await viewer(alice).getByRole('button', { name: 'Remove…' }).click();
  const form = alice.getByRole('dialog', { name: 'Remove a file' });
  await expect(form).toContainText('bobs.png');
  await form.getByRole('button', { name: 'Cancel' }).click();
  await expect(card(theirs, 'bobs.png')).toBeFocused();
  await alice.keyboard.press('Enter');
  await viewer(alice).getByRole('button', { name: 'Remove…' }).click();
  await form.getByRole('button', { name: 'Remove', exact: true }).click();
  await expect(card(theirs, 'bobs.png')).toHaveCount(0);

  await page.keyboard.press('Escape');
  await expect(card(files, 'bobs.png')).toHaveCount(0);
  await expect(card(files, 'alices.png')).toBeVisible();
  await other.close();
});

test('a comment comes with its files at once, and until then only its writer sees them', async ({ page, browser, yw }) => {
  const { queued } = await seedWidgets(yw);
  const other = await browser.newContext();
  const alice = await other.newPage();
  await signIn(alice, yw.url, yw.adminToken);
  await alice.goto(`${yw.url}/ui/kanban/items/${queued}`);
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  const comments = part(sheet, 'Comments');
  const field = sheet.getByLabel('Write a comment');
  await field.fill('Compare these');
  expect(await give(field, 'paste', { files: ['image.png'], text: '8812\t49.00' }), 'a copied part of a sheet is pasted as text').toBe(false);
  expect(await give(field, 'paste', { files: ['before.png'] })).toBe(true);
  await comments.locator('input[type="file"]').setInputFiles(file('after.png', DOT));
  await expect(comments.locator('.pending li')).toHaveText([/before\.png.*waits to be sent/, /after\.png.*waits to be sent/]);
  await expect(part(sheet, 'Files').getByRole('listitem')).toHaveCount(0);

  await page.route('**/ui/api/items/*/files?*after.png*', (route) => route.abort(), { times: 1 });
  await comments.getByRole('button', { name: 'Comment', exact: true }).click();
  await expect(comments.getByRole('alert')).toContainText('after.png did not reach the server, so nothing is sent.');
  await expect(field).toHaveValue('Compare these');
  await expect(part(windowOf(alice, 'widgets#3'), 'Comments').locator('.msg')).toHaveCount(0);

  await comments.getByRole('button', { name: 'Comment', exact: true }).click();
  for (const place of [comments, part(windowOf(alice, 'widgets#3'), 'Comments')]) {
    const said = place.locator('.msg').filter({ hasText: 'Compare these' });
    await expect(card(said, 'before.png')).toBeVisible();
    await expect(card(said, 'after.png')).toBeVisible();
  }
  await expect(comments.locator('.pending')).toHaveCount(0);
  await other.close();
});

test('a comment whose answer was lost is sent again as it is, and stands there once with its file', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  const comments = part(sheet, 'Comments');
  const send = comments.getByRole('button', { name: 'Comment', exact: true });
  await sheet.getByLabel('Write a comment').fill('Compare this');
  await comments.locator('input[type="file"]').setInputFiles(file('after.png', DOT));
  await page.route('**/ui/api/items/*/notes', async (route) => {
    await route.fetch();
    await route.abort();
  }, { times: 1 });
  await send.click();
  await expect(comments.getByRole('alert')).toContainText('it is added once');

  await send.click();
  await expect(sheet.getByLabel('Write a comment')).toHaveValue('');
  const said = comments.locator('.msg').filter({ hasText: 'Compare this' });
  await expect(said).toHaveCount(1);
  await expect(card(said, 'after.png')).toHaveCount(1);
});

test('files chosen for a new item are on it once it is created', async ({ page, yw }) => {
  await seedWidgets(yw);
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/kanban`);
  await page.getByRole('button', { name: 'New item' }).click();
  const form = page.getByRole('dialog', { name: 'New item' });
  await form.getByLabel('Title').fill('Send receipts by mail');
  await give(form.getByLabel('Title'), 'paste', { files: ['receipt.png'] });
  await form.getByRole('button', { name: 'Close' }).click();
  await page.getByRole('button', { name: 'New item' }).click();
  await expect(form.locator('.pending li')).toHaveText([/receipt\.png/]);
  await form.getByRole('button', { name: 'Create' }).click();
  await expect(form).toHaveCount(0);
  await page.getByRole('link', { name: 'Send receipts by mail' }).click();
  const files = part(page.locator('.sheet'), 'Files');
  await expect(card(files, 'receipt.png')).toBeVisible();
  await expect(files.locator('.pending')).toHaveCount(0);
});
