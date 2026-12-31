// @ts-check
/**
 * What a person sets for their browser and the keys of every page, in a real browser: the colours and
 * the folded rail hold on every page, after a reload and in the other tabs, the office's picture
 * included, and a folded rail takes nothing from a page without scripts or without a rail; `Enter`
 * sends once it was chosen, and once however long it is held; `?` shows the keys and `g` with a letter
 * goes to a screen, but not from a field; the palette does what the menu of the card in focus does and
 * starts a new item from any screen; and a comment that was not sent is still there after a visit to
 * another page. The settings say who the person is for the project, have the browser forget all it keeps
 * but the sign-in, and lead to where a problem with yw is reported.
 */

import { endSessions } from './end-session.js';
import { expect, test } from './fixtures.js';
import { holdBack } from './hold-back.js';
import { openItem, part, windowOf } from './item-window.js';
import { startRun } from './machine-api.js';
import { TITLES, seedWidgets } from './seed.js';
import { signIn, signOut } from './sign-in.js';
import { postMessage, startThread } from './yw-api.js';

/** The colour the page is drawn on. @param {import('@playwright/test').Page} page */
const ground = (page) => page.evaluate(() => getComputedStyle(document.body).backgroundColor);

/** The office as it is painted now. @param {import('@playwright/test').Page} page */
const painted = (page) => page.locator('.office__stage canvas').evaluate((canvas) => (canvas instanceof HTMLCanvasElement ? canvas.toDataURL() : ''));

/** @param {import('@playwright/test').Page} page */
const palette = (page) => page.getByRole('dialog', { name: 'Search, or do something' });

test('the colours and the rail a person chose hold on every page and in the other tabs', async ({ page, context, yw }) => {
  await signIn(page, yw.url, yw.adminToken);
  await page.emulateMedia({ colorScheme: 'light' });
  const light = await ground(page);
  await page.emulateMedia({ colorScheme: 'dark' });
  expect(await ground(page)).not.toBe(light);
  const { queued } = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, queued, 'alice-laptop', 'r-0123456789ab');
  await report({ state: 'implementing' });
  const beside = await context.newPage();
  await beside.emulateMedia({ colorScheme: 'dark', reducedMotion: 'reduce' });
  await beside.goto(`${yw.url}/ui/agents`);
  await expect(beside.locator('.office__name')).toHaveCount(1);
  const dark = await painted(beside);
  await beside.reload();
  await expect(beside.locator('.office__name')).toHaveCount(1);
  expect(await painted(beside), 'an office that stands still is painted the same each time').toBe(dark);
  await beside.emulateMedia({ colorScheme: 'dark', reducedMotion: 'reduce', forcedColors: 'active' });
  await beside.reload();
  await expect(beside.locator('.office__name')).toHaveCount(1);
  expect(await painted(beside), 'a picture keeps its colours where the system forces those of texts').toBe(dark);
  await beside.emulateMedia({ colorScheme: 'dark', reducedMotion: 'reduce', forcedColors: 'none' });

  await page.getByRole('link', { name: 'Settings' }).click();
  await page.getByRole('radio', { name: 'Light' }).check();
  expect(await ground(page)).toBe(light);
  await expect(beside.locator('html')).toHaveAttribute('data-theme', 'light');
  await expect.poll(() => painted(beside)).not.toBe(dark);
  await page.getByRole('checkbox', { name: 'Fold the left panel on wide screens' }).check();
  await page.goto(`${yw.url}/ui/claims`);
  expect(await ground(page)).toBe(light);
  await page.getByRole('button', { name: 'Show the left panel' }).click();
  await expect(page.getByRole('button', { name: 'Fold the left panel' })).toBeFocused();
  await expect(beside.locator('html')).not.toHaveAttribute('data-rail');

  await page.getByRole('button', { name: 'Sign out' }).click();
  await expect(page.getByLabel('Paste your token')).toBeVisible();
  expect(await ground(page)).toBe(light);
});

test('a folded rail takes the name from no page without a rail, and nothing at all where no script can show it', async ({ page, browser, yw }) => {
  const folded = { name: 'yw_rail', value: 'folded', url: `${yw.url}/ui` };
  await page.context().addCookies([folded]);
  await page.goto(`${yw.url}/ui/login`);
  await expect(page.locator('html')).toHaveAttribute('data-rail', 'folded');
  await expect(page.getByText('Yardwright', { exact: true })).toBeVisible();

  const plain = await browser.newContext({ javaScriptEnabled: false });
  const still = await plain.newPage();
  await signIn(still, yw.url, yw.memberToken);
  await plain.addCookies([folded]);
  await still.goto(`${yw.url}/ui/claims`);
  await expect(still.locator('html')).toHaveAttribute('data-rail', 'folded');
  await expect(still.getByRole('link', { name: 'Kanban' })).toBeVisible();
  await expect(still.getByRole('button', { name: 'Show the left panel' })).toBeHidden();
  await plain.close();
});

test('the focus stays with the button of the rail when the rail is folded from the palette or read again', async ({ page, yw }) => {
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/claims`);
  const fold = page.getByRole('button', { name: 'Fold the left panel' });
  await fold.focus();
  await startThread(yw.url, yw.memberToken, { subject: 'Rounding rules', to: ['alice'], body: 'Half up?' });
  await expect(page.getByRole('link', { name: /^Inbox/ })).toContainText('1');
  await expect(fold).toBeFocused();

  await page.locator('.rail form[data-search]').click();
  await page.keyboard.type('left panel');
  await expect(palette(page).getByRole('option').first()).toContainText('Fold the left panel');
  await page.keyboard.press('ControlOrMeta+Enter');
  await expect(palette(page)).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Show the left panel' })).toBeFocused();
});

test('a list of the keys that is slow to come opens once, and says what Escape closes on its page', async ({ page, yw }) => {
  await signIn(page, yw.url, yw.adminToken);
  const release = await holdBack(page, '**/key-help-view*');
  await page.goto(`${yw.url}/ui/claims`);
  const asked = page.waitForRequest('**/key-help-view*');
  await page.keyboard.press('?');
  await asked;
  await page.keyboard.press('?');
  release();
  const keys = page.getByRole('dialog', { name: 'Keys' });
  await expect(keys).toHaveCount(1);
  await expect(keys.locator('dl > div').filter({ hasText: 'Close what is open beside the list' }).locator('kbd')).toHaveText('esc');
  await page.keyboard.press('Escape');
  await expect(keys).toHaveCount(0);
});

test('the keys are shown on ?, and g with a letter goes to a screen, but not from a field', async ({ page, yw }) => {
  await seedWidgets(yw);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban`);
  const heading = page.getByRole('heading', { name: 'Kanban', exact: true });
  await expect(page.getByRole('link', { name: TITLES.queued })).toBeVisible();
  await heading.focus();
  await page.keyboard.press('?');
  const keys = page.getByRole('dialog', { name: 'Keys' });
  await expect(keys).toContainText('Go from card to card');
  await expect(keys).toContainText('Agents');
  await page.keyboard.press('Escape');
  await expect(keys).toHaveCount(0);
  await expect(heading).toBeFocused();

  const find = page.getByRole('searchbox', { name: 'Find a card' });
  await find.pressSequentially('g?');
  await expect(find).toHaveValue('g?');
  await expect(keys).toHaveCount(0);

  await heading.focus();
  await page.keyboard.press('g');
  await page.keyboard.press('n');
  await page.waitForURL(`${yw.url}/ui/`);
  await page.keyboard.press('g');
  await page.keyboard.press('Shift');
  await page.keyboard.press('a');
  await page.waitForURL(`${yw.url}/ui/agents`);

  await page.goto(`${yw.url}/ui/settings`);
  await page.getByRole('radio', { name: 'Dark' }).check();
  await page.keyboard.press('g');
  await page.keyboard.press('a');
  await page.waitForURL(`${yw.url}/ui/agents`);
});

test('the palette starts a new item from any screen and does what the menu of the card in focus does', async ({ page, yw }) => {
  await seedWidgets(yw);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/claims`);
  await page.keyboard.press('/');
  await page.keyboard.type('new');
  await expect(palette(page).getByRole('option').first()).toContainText('New item');
  // Safari tells of the Enter that ends the composing of a letter when the composing is over already.
  await palette(page).getByRole('combobox').dispatchEvent('keydown', { key: 'Enter', keyCode: 229 });
  await expect(palette(page)).toBeVisible();
  await page.keyboard.press('Enter');
  const form = page.getByRole('dialog', { name: 'New item', exact: true });
  await expect(form).toBeVisible();
  await expect(page).toHaveURL(`${yw.url}/ui/kanban`);
  await page.keyboard.press('Escape');
  await expect(form).toHaveCount(0);

  await page.getByRole('link', { name: TITLES.queued }).focus();
  await page.keyboard.press('ControlOrMeta+k');
  await expect(palette(page).getByRole('option').first()).toContainText('widgets#3');
  await page.keyboard.type('dupl');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('dialog', { name: 'New item like widgets#3' })).toBeVisible();
});

test('Enter sends a comment once the person chose so in any tab, and Shift with Enter makes a new line', async ({ page, context, yw }) => {
  const { queued } = await seedWidgets(yw);
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  const field = sheet.getByLabel('Write a comment');
  await field.fill('One');
  await field.press('Enter');
  await expect(field).toHaveValue('One\n');
  await field.press('ControlOrMeta+Enter');
  await expect(part(sheet, 'Comments').locator('.msg')).toHaveCount(1);

  await page.goto(`${yw.url}/ui/settings`);
  const beside = await context.newPage();
  await beside.goto(`${yw.url}/ui/settings`);
  await beside.getByRole('radio', { name: /^Enter/ }).check();
  await expect(page.getByRole('radio', { name: /^Enter/ })).toBeChecked();
  const keys = page.getByRole('dialog', { name: 'Keys' });
  const sending = keys.locator('dl > div').filter({ hasText: 'Send a comment, an answer or a message' });
  await page.getByRole('button', { name: 'Show the keys' }).click();
  await expect(keys.getByText('Show these keys')).toBeVisible();
  await expect(sending, 'this page has nothing to send').toHaveCount(0);
  await expect(keys.locator('dl > div').filter({ hasText: 'Insert a saved text' }).locator('kbd')).toHaveText(['@']);
  await page.goto(`${yw.url}/ui/kanban`);
  await expect(page.getByRole('link', { name: TITLES.working })).toBeVisible();
  await page.keyboard.press('?');
  await expect(sending.locator('kbd')).toHaveText(['Enter', /. Enter$/]);
  await page.goto(`${yw.url}/ui/kanban/items/${queued}`);
  await field.fill('Two');
  await field.press('Shift+Enter');
  await page.keyboard.type('lines');
  await expect(field).toHaveValue('Two\nlines');
  await field.press('Enter');
  await expect(part(sheet, 'Comments').locator('.msg')).toHaveCount(2);
});

test('a message goes once, however long its key is held and however often it is pressed until the page answers', async ({ page, yw }) => {
  const thread = await startThread(yw.url, yw.adminToken, { subject: 'Rounding rules', to: ['bob'], body: 'Half up?' });
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/inbox/${thread}`);
  const address = `**/ui/threads/${thread}/messages`;
  let sent = 0;
  page.on('request', (request) => {
    sent += request.method() === 'POST' && request.url().endsWith(`/threads/${thread}/messages`) ? 1 : 0;
  });
  const release = await holdBack(page, address);
  await page.getByRole('textbox', { name: 'Message' }).fill('Half even.');
  const asked = page.waitForRequest(address);
  await page.keyboard.down('ControlOrMeta');
  await page.keyboard.down('Enter');
  await page.keyboard.down('Enter');
  await asked;
  await page.keyboard.up('Enter');
  await page.keyboard.press('Enter');
  await page.keyboard.up('ControlOrMeta');
  release();
  const messages = page.locator('.msg').filter({ hasText: 'Half even.' });
  await expect(messages).toHaveCount(1);
  await postMessage(yw.url, yw.adminToken, thread, 'Then even.');
  await expect(page.locator('.msg').filter({ hasText: 'Then even.' })).toBeVisible();
  await expect(messages).toHaveCount(1);
  expect(sent).toBe(1);
});

test('a comment that was not sent is there after a visit to another page, and gone once it is sent or the person signs out', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  const field = sheet.getByLabel('Write a comment');
  await field.fill('Half up?');
  await page.goto(`${yw.url}/ui/claims`);
  await page.goto(`${yw.url}/ui/kanban/items/${queued}`);
  await expect(field).toHaveValue('Half up?');
  await expect(sheet).toContainText('You typed this earlier. It is not sent yet.');
  await field.press('End');
  await page.keyboard.type(' Or even?');
  await expect(sheet, 'it is typed now').not.toContainText('You typed this earlier');
  await field.press('ControlOrMeta+Enter');
  await expect(part(sheet, 'Comments').locator('.msg')).toContainText('Half up? Or even?');
  await page.reload();
  await expect(field).toHaveValue('');
  await expect(sheet).not.toContainText('You typed this earlier');

  await field.fill('Never mind');
  await page.goto(`${yw.url}/ui/claims`);
  await signOut(page, yw.url);
  await openItem(page, yw, queued);
  await expect(field).toHaveValue('');
});

test('a sign-out that was refused takes nothing away of what was not sent, nor does the next person who signs out there', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await openItem(page, yw, queued);
  const field = windowOf(page, 'widgets#3').getByLabel('Write a comment');
  await field.fill('Half up?');
  await page.goto(`${yw.url}/ui/claims`);
  endSessions(yw.database);
  const beside = await page.context().newPage();
  await signIn(beside, yw.url, yw.adminToken);
  await page.getByRole('button', { name: 'Sign out' }).click();
  await expect(page, 'the page is of the session before').toHaveURL(`${yw.url}/ui/logout`);
  await signOut(page, yw.url);
  await openItem(page, yw, queued);
  await expect(field).toHaveValue('Half up?');
});

test('the settings say who the person is for the project, and how they get a new token', async ({ page, yw }) => {
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/settings`);
  const you = page.getByRole('region', { name: 'You' });
  await expect(you.getByRole('term')).toHaveText(['Name', 'Handle', 'Role', 'Project', 'Member since']);
  await expect(you.getByRole('definition').nth(1)).toHaveText('bob');
  await expect(you.getByRole('definition').nth(2)).toHaveText('Member');
  await expect(you).toContainText('yw admin token rotate bob');
});

test('a browser forgets what it keeps once the person agrees, and they stay signed in', async ({ page, context, yw }) => {
  const { queued } = await seedWidgets(yw);
  await page.emulateMedia({ colorScheme: 'light' });
  await openItem(page, yw, queued);
  const light = await ground(page);
  const field = windowOf(page, 'widgets#3').getByLabel('Write a comment');
  await field.fill('Half up?');
  await page.goto(`${yw.url}/ui/settings`);
  await page.getByRole('radio', { name: 'Zed' }).check();
  await page.getByRole('radio', { name: 'Dark' }).check();
  await page.getByRole('checkbox', { name: 'Fold the left panel on wide screens' }).check();
  const beside = await context.newPage();
  await beside.goto(`${yw.url}/ui/settings`);
  await expect(beside.getByRole('radio', { name: 'Zed' })).toBeChecked();
  const kept = async () => (await context.cookies()).filter(({ name }) => name === 'yw_language').map(({ value }) => value);
  await page.getByRole('radio', { name: 'Українська' }).check();
  await expect.poll(kept).toEqual(['uk']);

  const asks = page.getByRole('button', { name: 'Forget it…' });
  const question = page.getByRole('group', { name: 'Forget what this browser keeps?' });
  await asks.press('Enter');
  await expect(question).toBeFocused();
  await expect(question).toContainText('what was typed in this tab and not sent');
  await question.getByRole('button', { name: 'Cancel' }).press('Enter');
  await expect(asks).toBeFocused();
  await expect(page.getByRole('radio', { name: 'Zed' })).toBeChecked();

  await asks.press('Enter');
  await question.getByRole('button', { name: 'Forget it' }).press('Enter');
  await expect(page.getByText('Forgotten. You are still signed in.')).toBeVisible();
  await expect(asks).toBeFocused();
  for (const tab of [page, beside]) {
    await expect(tab.getByRole('group', { name: 'What opens the files of a run' }).getByRole('radio', { name: 'None' })).toBeChecked();
    await expect(tab.getByRole('radio', { name: 'As the system is' })).toBeChecked();
    await expect(tab.getByRole('radio', { name: 'As the browser asks' })).toBeChecked();
    await expect(tab.locator('html')).not.toHaveAttribute('data-rail');
  }
  expect(await ground(page)).toBe(light);
  expect(await page.evaluate(() => [...Object.keys(localStorage), ...Object.keys(sessionStorage)])).toEqual([]);
  expect(await kept()).toEqual([]);

  await page.goto(`${yw.url}/ui/kanban/items/${queued}`);
  await expect(field, 'the person is signed in').toHaveValue('');
});

test('a report of a problem names the releases, and neither the project, the person nor the server', async ({ page, context, yw }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/settings`);
  await page.getByRole('button', { name: 'Report a problem with Yardwright…' }).press('Enter');
  const report = page.getByRole('group', { name: 'Report a problem with Yardwright' });
  await expect(report).toBeFocused();
  const text = await report.getByLabel('What the report says').innerText();
  expect(text).toMatch(/Server: yw \d+\.\d+\.\d+/);
  expect(text).toContain(await page.evaluate(() => navigator.userAgent));
  const told = `${text} ${await report.getByRole('link', { name: 'Go on to GitHub' }).getAttribute('href')}`;
  for (const kept of ['widgets', 'bob', new URL(yw.url).host]) {
    expect(told).not.toContain(kept);
  }
  await expect(report.getByRole('link', { name: 'Go on to GitHub' })).toHaveAttribute('rel', /noreferrer/);

  await report.getByRole('button', { name: 'Copy the text' }).press('Enter');
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe(text);
  await report.getByRole('button', { name: 'Close' }).press('Enter');
  await expect(page.getByRole('button', { name: 'Report a problem with Yardwright…' })).toBeFocused();
});
