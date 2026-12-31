// @ts-check
/**
 * The page of the project: an admin names it, colours it and looks after who is in it, everybody else
 * reads it, and the pages of the others show each change without being loaded again.
 */

import { readFile } from 'node:fs/promises';

import { deleteProject } from './delete-project.js';
import { expect, test } from './fixtures.js';
import { expectSameDocument, markDocument } from './same-document.js';
import { signIn } from './sign-in.js';
import { applySettings, claimItem, importItems, openSession, takeSlot, widgetsSettings } from './yw-api.js';

/** @typedef {import('@playwright/test').Page} Page */

/** @param {Page} page @param {string} name */
const part = (page, name) => page.getByRole('region', { name, exact: true });

/** The field a project is named in. @param {Page} page */
const nameField = (page) => part(page, 'Name and colour').getByRole('textbox', { name: 'Name' });

/** The project as the left panel names it. @param {Page} page */
const named = (page) => page.locator('#rail .brand__project');

/** Opens the page of the project, once it is drawn. @param {Page} page @param {string} url @param {string} token */
async function openProject(page, url, token) {
  await signIn(page, url, token);
  await page.goto(`${url}/ui/project`);
  await expect(part(page, 'People').getByRole('listitem')).not.toHaveCount(0);
}

/** Chooses what to do with a member in the menu of their row. @param {Page} page @param {string} handle @param {string} what */
async function choose(page, handle, what) {
  await part(page, 'People').getByRole('button', { name: `What to do with ${handle}` }).click();
  await page.getByRole('menuitem', { name: what }).click();
}

test('a name and a colour an admin gives are on the open board of another member, and what commands call the project stays', async ({ page, browser, yw }) => {
  const elsewhere = await browser.newContext();
  const board = await elsewhere.newPage();
  await signIn(board, yw.url, yw.memberToken);
  await board.goto(`${yw.url}/ui/kanban`);
  await expect(named(board)).toHaveText('widgets');
  await markDocument(board);

  await openProject(page, yw.url, yw.adminToken);
  const look = part(page, 'Name and colour');
  await nameField(page).fill('Widgets shop');
  await look.getByRole('radio', { name: 'green' }).check();
  await nameField(page).press('Enter');
  await expect(look.getByText('Saved.')).toBeVisible();
  await expect(look).toContainText('call it widgets');

  await expect(named(board)).toHaveText('Widgets shop');
  await expect(named(board)).toHaveClass(/\blc-green\b/);
  await expect(board).toHaveTitle('Kanban · Widgets shop · Yardwright');
  await expectSameDocument(board);
  await board.goto(`${yw.url}/ui/settings`);
  await expect(part(board, 'You')).toContainText('widgets');
  await elsewhere.close();
});

test('what an admin typed stays when another admin renames the project, and they choose which name it keeps', async ({ page, browser, yw }) => {
  await openProject(page, yw.url, yw.adminToken);
  const mine = part(page, 'Name and colour');
  await nameField(page).fill('Mine');

  const elsewhere = await browser.newContext();
  const other = await elsewhere.newPage();
  await openProject(other, yw.url, yw.adminToken);
  const theirs = part(other, 'Name and colour');
  await nameField(other).fill('Theirs');
  await theirs.getByRole('button', { name: 'Save', exact: true }).click();

  await expect(mine).toContainText('Somebody changed it after you began. Now it is Theirs.');
  await expect(nameField(page)).toHaveValue('Mine');
  await expect(nameField(page)).toBeFocused();
  await mine.getByRole('button', { name: 'Save mine' }).click();
  await expect(mine.getByText('Saved.')).toBeVisible();
  await expect(named(other)).toHaveText('Mine');
  await expect(nameField(other)).toHaveValue('Mine');
  await elsewhere.close();
});

test('an admin reads what a member holds before they remove them, and what was released after', async ({ page, yw }) => {
  await applySettings(yw.url, yw.adminToken, widgetsSettings({ slots: [{ name: 'staging', max_hold: '2h' }] }));
  const [one = 0, two = 0] = await importItems(yw.url, yw.adminToken, [
    { ref: 'gh:acme/widgets#1', title: 'Round the invoice totals' },
    { ref: 'gh:acme/widgets#2', title: 'Refund the duplicate charges' },
  ]);
  const session = await openSession(yw.url, yw.memberToken, 'bob-desktop');
  await claimItem(yw.url, yw.memberToken, one, session);
  await claimItem(yw.url, yw.memberToken, two, session);
  await takeSlot(yw.url, yw.memberToken, 'staging', session, 'try the refunds');
  await openProject(page, yw.url, yw.adminToken);

  // The first read fails: the dialog says so and lets the admin ask again.
  await page.route('**/members/bob/holdings', (route) => route.abort(), { times: 1 });
  await choose(page, 'bob', 'Remove…');
  const dialog = page.getByRole('dialog');
  await expect(dialog).toContainText('What they hold could not be read.');
  await dialog.getByRole('button', { name: 'Ask again' }).click();
  await expect(dialog).toContainText('2 items they hold become free.');
  await expect(dialog).toContainText('They leave the slot staging.');

  const remove = dialog.getByRole('button', { name: 'Remove' });
  await dialog.getByLabel('Type bob').fill('bo');
  await expect(remove).toHaveAttribute('aria-disabled', 'true');
  await dialog.getByLabel('Type bob').fill('bob');
  await remove.click();
  const left = part(page, 'People').getByRole('group', { name: 'bob is removed' });
  await expect(left).toContainText('Free now: gh:acme/widgets#1 Round the invoice totals.');
  await expect(left).toContainText('Free now: gh:acme/widgets#2 Refund the duplicate charges.');
  await expect(left).toContainText('They left the slot staging.');
  await expect(part(page, 'People').getByRole('button', { name: 'What to do with bob' })).toHaveCount(0);
  await left.getByRole('button', { name: 'Close' }).press('Enter');
  await expect(page.getByRole('button', { name: 'Add an integration…' })).toBeFocused();
});

test('a new token is shown once, and is nowhere on the page after the admin says they have it', async ({ page, yw }) => {
  await openProject(page, yw.url, yw.adminToken);
  await choose(page, 'bob', 'New token…');
  await expect(page.getByRole('dialog')).toContainText('Their browser sessions end.');
  await page.getByRole('dialog').getByRole('button', { name: 'Make a new token' }).click();
  const shown = page.getByRole('dialog', { name: 'The token of bob' });
  const token = await shown.getByText(/^yw_/).innerText();
  await expect(shown).toContainText('yw login');

  await page.keyboard.press('Escape');
  await expect(shown).toContainText('Do you have it?');
  await page.keyboard.press('Escape');
  await expect(shown).toBeVisible();
  await shown.getByRole('button', { name: 'I have it' }).press('Enter');
  await expect(shown).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'What to do with bob' })).toBeFocused();

  const kept = await page.evaluate(() => [
    document.documentElement.outerHTML, window.location.href, ...Object.values(window.sessionStorage), ...Object.values(window.localStorage),
  ].join('\n'));
  expect(kept).not.toContain(token);
  const asks = (/** @type {string} */ bearer) => fetch(`${yw.url}/v1/me`, { headers: { authorization: `Bearer ${bearer}` } });
  expect((await asks(token)).status).toBe(200);
  expect((await asks(yw.memberToken)).status).toBe(401);
});

test('an integration is added with a token of its own, and stands apart from the people', async ({ page, yw }) => {
  await openProject(page, yw.url, yw.adminToken);
  await page.getByRole('button', { name: 'Add an integration…' }).click();
  await page.getByRole('dialog').getByLabel('Name').fill('Tracker bridge');
  await page.getByRole('dialog').getByLabel('Handle').fill('alice');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('dialog').getByRole('alert')).toContainText('alice');
  await page.getByRole('dialog').getByLabel('Handle').fill('tracker-bridge');
  await page.keyboard.press('Enter');
  const shown = page.getByRole('dialog', { name: 'The token of tracker-bridge' });
  await expect(shown).toContainText('YW_TOKEN');
  await shown.getByRole('button', { name: 'I have it' }).click();

  const row = page.getByRole('list', { name: 'Integrations' }).getByRole('listitem');
  await expect(row).toContainText('Tracker bridge');
  await row.getByRole('button', { name: 'What to do with tracker-bridge' }).click();
  await expect(page.getByRole('menuitem')).toHaveText(['New token…', 'Remove…']);
});

test('a role is changed from the keyboard, and whoever lost it reads the page as everybody does', async ({ page, browser, yw }) => {
  const elsewhere = await browser.newContext();
  const bobs = await elsewhere.newPage();
  await openProject(bobs, yw.url, yw.memberToken);
  await expect(bobs.getByRole('main')).toContainText('Only an admin can change something here. Ask Alice Example (alice).');
  await expect(bobs.getByRole('button', { name: /What to do with/ })).toHaveCount(0);

  await openProject(page, yw.url, yw.adminToken);
  const menu = page.getByRole('button', { name: 'What to do with bob' });
  await menu.focus();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('menuitem').first()).toBeFocused();
  await page.keyboard.press('Enter');
  await page.getByRole('dialog').getByRole('button', { name: 'Make an admin' }).press('Enter');
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(menu).toBeFocused();
  await expect(bobs.getByRole('button', { name: 'What to do with alice' })).toBeVisible();

  // One's own row has neither a token nor a removal.
  await page.getByRole('button', { name: 'What to do with alice' }).click();
  await expect(page.getByRole('menuitem')).toHaveText(['Make a member…']);
  await page.getByRole('menuitem').click();
  await page.getByRole('dialog', { name: 'Stop being an admin?' }).getByRole('button', { name: 'Make a member' }).click();
  await expect(page.getByRole('main')).toContainText('Ask Bob Example (bob).');
  await expect(page.getByRole('button', { name: /What to do with/ })).toHaveCount(0);
  await elsewhere.close();
});

test('every member downloads the items, also of a project that can only be read', async ({ page, browser, yw }) => {
  await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#1', title: 'Round the invoice totals' }]);
  const elsewhere = await browser.newContext();
  const admins = await elsewhere.newPage();
  await openProject(admins, yw.url, yw.adminToken);
  await expect(admins.getByRole('button', { name: 'What to do with bob' })).toBeVisible();
  await openProject(page, yw.url, yw.memberToken);
  await deleteProject(admins, 'widgets');
  await expect(admins.getByRole('note')).toContainText('alice asked to delete this project');
  await expect(admins.getByRole('button', { name: /What to do with|Save|Add an integration/ })).toHaveCount(0);

  const begins = page.waitForEvent('download');
  await part(page, 'Download the items').getByRole('link', { name: 'Table (CSV)' }).click();
  const file = await begins;
  expect(file.suggestedFilename()).toMatch(/^widgets-.*\.csv$/);
  expect(await readFile(await file.path(), 'utf-8')).toContain('Round the invoice totals');
  await elsewhere.close();
});

test('a long name fits a phone', async ({ page, yw }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openProject(page, yw.url, yw.adminToken);
  await nameField(page).fill('W'.repeat(60));
  await part(page, 'Name and colour').getByRole('button', { name: 'Save', exact: true }).click();
  await expect(named(page)).toHaveText('W'.repeat(60));
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
});
