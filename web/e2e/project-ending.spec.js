// @ts-check
/**
 * The beginning and the end of a project in the browser: an admin makes one and goes on in it, and has
 * one deleted, which everybody in it is told and any admin takes back until its time is over.
 */

import { expect, serverBinary, test } from './fixtures.js';
import { ADMINS_MAKE_PROJECTS, startServer } from './server-process.js';
import { signIn } from './sign-in.js';
import { applySettings, importItems, widgetsSettings } from './yw-api.js';

/** @typedef {import('@playwright/test').Page} Page */

/** Opens the page of the project, once it is drawn. @param {Page} page @param {string} url @param {string} token */
async function openProject(page, url, token) {
  await signIn(page, url, token);
  await page.goto(`${url}/ui/project`);
  await expect(page.getByRole('region', { name: 'People', exact: true }).getByRole('listitem')).not.toHaveCount(0);
}

/** The project as the left panel names it. @param {Page} page */
const named = (page) => page.locator('#rail .brand__project');

/** The words typed on the board that the tab still keeps. @param {Page} page */
const keptWords = (page) => page.evaluate(() => Object.keys(sessionStorage).filter((name) => name.startsWith('yw.draft.')).length);

test('an admin makes a project and goes on on its empty board, signed out of the one they came from', async ({ page }) => {
  const yw = await startServer(serverBinary(), ADMINS_MAKE_PROJECTS);
  try {
    await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#4', title: 'Export orders' }]);
    await signIn(page, yw.url, yw.adminToken);
    await page.goto(`${yw.url}/ui/kanban?new=1`);
    await page.getByRole('dialog', { name: 'New item' }).getByLabel('Title').fill('Weigh a parcel');
    await expect.poll(() => keptWords(page)).toBe(1);

    await page.goto(`${yw.url}/ui/project`);
    await page.getByRole('button', { name: 'New project…' }).click();
    const form = page.getByRole('dialog', { name: 'New project' });
    const slug = form.getByLabel('Slug');
    await form.getByLabel('Name').fill('Widgets');
    await expect(slug, 'it follows the name').toHaveValue('widgets');
    await form.getByRole('button', { name: 'Make the project' }).click();
    await expect(form.getByText('There is a project called widgets on this server already. Choose another slug.')).toBeVisible();
    await expect(slug).toBeFocused();
    await slug.fill('gadgets');
    await form.getByLabel('Name').fill('Gadgets shop');
    await expect(slug, 'it is what the person typed').toHaveValue('gadgets');
    await form.getByRole('radio', { name: 'teal' }).check();
    await form.getByRole('button', { name: 'Make the project' }).click();

    const shown = page.getByRole('dialog', { name: 'Your token for gadgets' });
    const token = await shown.getByText(/^yw_/).innerText();
    await shown.getByRole('button', { name: 'I have it' }).click();
    const leaving = page.getByRole('dialog', { name: 'Open the board of gadgets?' });
    await expect(leaving).toContainText('signs out of widgets');
    await expect(leaving).toContainText('typed in this tab');
    await leaving.getByRole('button', { name: 'Open its board' }).click();

    await expect(page).toHaveURL(`${yw.url}/ui/kanban`);
    await expect(named(page)).toHaveText('Gadgets shop');
    await expect(named(page)).toHaveClass(/\blc-teal\b/);
    await expect(page.getByRole('button', { name: 'New item' }).first()).toBeVisible();
    await expect(page.locator('[data-card]')).toHaveCount(0);
    expect(await keptWords(page)).toBe(0);
    await signIn(page, yw.url, token);
    await expect(named(page)).toHaveText('Gadgets shop');
  } finally {
    await yw.stop();
  }
});

test('a project whose answer is lost is asked for again as it was, also from a dialog opened anew, and is made once', async ({ page }) => {
  const yw = await startServer(serverBinary(), ADMINS_MAKE_PROJECTS);
  try {
    await openProject(page, yw.url, yw.adminToken);
    await page.route('**/ui/api/projects', async (route) => {
      await route.fetch();
      await route.abort();
    }, { times: 1 });
    const opens = page.getByRole('button', { name: 'New project…' });
    const form = page.getByRole('dialog', { name: 'New project' });
    await opens.click();
    await form.getByLabel('Name').fill('Gadgets shop');
    await form.getByRole('button', { name: 'Make the project' }).click();
    await expect(form.getByRole('alert')).toContainText('No answer came');
    await form.getByRole('button', { name: 'Cancel' }).click();
    await opens.click();
    await expect(form.getByRole('alert')).toContainText('No answer came');
    await expect(form.getByLabel('Slug')).toHaveValue('gadgets-shop');
    await expect(form.getByLabel('Slug')).toBeDisabled();
    await form.getByRole('button', { name: 'Send it again' }).click();
    await expect(page.getByRole('dialog', { name: 'Your token for gadgets-shop' })).toBeVisible();
  } finally {
    await yw.stop();
  }
});

test('a deletion that an admin begins refuses what another member typed and keeps it, until it is taken back from the notice', async ({ page, browser, yw }) => {
  await applySettings(yw.url, yw.adminToken, widgetsSettings());
  await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#4', title: 'Export orders' }]);
  const elsewhere = await browser.newContext();
  const theirs = await elsewhere.newPage();
  await signIn(theirs, yw.url, yw.memberToken);
  await theirs.goto(`${yw.url}/ui/kanban?new=1`);
  const typed = theirs.getByRole('dialog', { name: 'New item' });
  await typed.getByLabel('Title').fill('Weigh a parcel');

  await openProject(page, yw.url, yw.adminToken);
  await page.getByRole('button', { name: 'Delete this project…' }).click();
  const asked = page.getByRole('dialog', { name: 'Delete widgets' });
  await expect(asked).toContainText('2 people lose it');
  await expect(asked).toContainText('1 item goes');
  await expect(asked).toContainText('7 days');
  const send = asked.getByRole('button', { name: 'Delete this project' });
  await asked.getByLabel('Type widgets').fill('gadgets');
  await expect(send).toHaveAttribute('aria-disabled', 'true');
  await asked.getByLabel('Type widgets').fill('widgets');
  await send.click();
  await expect(asked).toBeHidden();
  const notice = page.getByRole('note').filter({ hasText: 'alice asked to delete this project' });
  await expect(notice).toBeVisible();
  await expect(page.getByRole('button', { name: 'Delete this project…' })).toHaveCount(0);
  await expect(page.getByRole('heading', { name: 'Project', exact: true }), 'the focus is not lost with the button').toBeFocused();

  await expect(theirs.getByRole('note').filter({ hasText: 'alice asked to delete this project' })).toBeAttached();
  await typed.getByRole('button', { name: 'Create', exact: true }).click();
  await expect(typed.getByRole('alert').filter({ hasText: 'This project is to be deleted. Until then it can only be read.' })).toBeVisible();
  await expect(typed.getByLabel('Title')).toHaveValue('Weigh a parcel');

  await notice.getByRole('button', { name: 'Keep the project' }).click();
  await expect(page).toHaveURL(`${yw.url}/ui/project`);
  await expect(page.getByRole('button', { name: 'Delete this project…' })).toBeVisible();
  await expect(notice).toHaveCount(0);
  await expect(theirs.getByRole('note').filter({ hasText: 'alice asked to delete this project' })).toHaveCount(0);
  await typed.getByRole('button', { name: 'Create', exact: true }).click();
  await expect(typed).toBeHidden();
  await expect(theirs.getByRole('link', { name: 'Weigh a parcel' })).toBeVisible();
  await elsewhere.close();
});
