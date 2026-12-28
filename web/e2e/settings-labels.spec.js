// @ts-check
/**
 * The labels of the project in the settings: any member adds, renames, recolours and deletes them for
 * everybody, and the pages of the others show it without being loaded again.
 */

import { expect, test } from './fixtures.js';
import { TITLES, seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';
import { deleteLabel, importItems, labelItem, saveLabel } from './yw-api.js';

/** The part of the settings the labels are in. @param {import('@playwright/test').Page} page */
const kept = (page) => page.getByRole('region', { name: 'Labels', exact: true });

/** @param {import('@playwright/test').Page} page */
const names = (page) => kept(page).getByRole('listitem').getByRole('heading');

test('a label one member keeps, renames and deletes is so on the pages of another at once', async ({ page, browser, yw }) => {
  const seeded = await seedWidgets(yw);
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/settings`);
  await expect(kept(page)).toContainText('The project has none yet.');
  const context = await browser.newContext();
  const settings = await context.newPage();
  await signIn(settings, yw.url, yw.adminToken);
  await settings.goto(`${yw.url}/ui/settings`);
  await expect(kept(settings)).toContainText('The project has none yet.');
  const board = await context.newPage();
  await board.goto(`${yw.url}/ui/kanban`);
  await expect(board.locator('[data-card]').first()).toBeVisible();

  await kept(page).getByRole('button', { name: 'Add a label' }).click();
  const adding = kept(page).getByRole('form', { name: 'A new label' });
  await expect(adding.getByLabel('Name')).toBeFocused();
  await page.keyboard.type('Needs  Design');
  await adding.getByRole('radio', { name: 'violet' }).check();
  await page.keyboard.press('Enter');
  await expect(names(page)).toHaveText(['needs design']);
  await expect(names(settings)).toHaveText(['needs design']);
  await expect(names(settings).locator('.lc-violet')).toBeVisible();
  await board.getByRole('button', { name: 'Cards with: Any label' }).click();
  await expect(board.getByRole('checkbox', { name: 'needs design' })).toBeVisible();
  await board.keyboard.press('Escape');

  await labelItem(yw.url, yw.memberToken, seeded.working, ['needs design']);
  await labelItem(yw.url, yw.memberToken, seeded.review, ['needs design']);
  await expect(kept(settings).getByRole('listitem'), 'a page that asks before a label goes knows its items').toContainText('On 2 items');
  await kept(page).getByRole('button', { name: 'Change needs design' }).click();
  const changing = kept(page).getByRole('form', { name: 'Change needs design' });
  await expect(changing.getByRole('radio', { name: 'violet' })).toBeChecked();
  await changing.getByLabel('Name').fill('ux');
  await changing.getByRole('radio', { name: 'teal' }).check();
  await changing.getByRole('button', { name: 'Save' }).click();
  await expect(kept(page).getByRole('button', { name: 'Change ux' })).toBeFocused();
  await expect(kept(page).getByRole('listitem')).toContainText('On 2 items');
  await expect(board.getByRole('article').filter({ hasText: TITLES.working }).locator('.lbl.lc-teal')).toHaveText('ux');

  await kept(page).getByRole('button', { name: 'Delete ux' }).click();
  const question = kept(page).getByRole('group', { name: 'Delete ux?' });
  await expect(question).toContainText('2 items have it, and will not have it any more.');
  await question.getByRole('button', { name: 'Delete', exact: true }).click();
  await expect(kept(page).getByRole('button', { name: 'Add a label' })).toBeFocused();
  await expect(kept(settings)).toContainText('The project has none yet.');
  await expect(board.locator('.lbl')).toHaveCount(0);
  await context.close();
});

test('a form keeps what was typed when its label is deleted meanwhile, and says that it is gone', async ({ page, yw }) => {
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/settings`);
  await kept(page).getByRole('button', { name: 'Add a label' }).click();
  await page.keyboard.type('bug');
  await page.keyboard.press('Enter');
  await kept(page).getByRole('button', { name: 'Change bug' }).click();
  const changing = kept(page).getByRole('form', { name: 'Change bug' });
  await changing.getByLabel('Name').fill('defect');
  const readAgain = page.waitForResponse((response) => response.url().endsWith('/ui/api/labels'));
  await deleteLabel(yw.url, yw.memberToken, 'bug');
  await readAgain;
  await changing.getByRole('button', { name: 'Save' }).click();
  await expect(changing.getByRole('alert')).toContainText('bug');
  await expect(changing.getByLabel('Name')).toHaveValue('defect');
  await changing.getByRole('button', { name: 'Cancel' }).click();
  await expect(kept(page)).toContainText('The project has none yet.');
  await expect(kept(page).getByRole('button', { name: 'Add a label' })).toBeFocused();
});

test('many items that come at once have the labels read again once', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await saveLabel(yw.url, yw.memberToken, 'bug', 'red');
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/settings`);
  await expect(names(page)).toHaveText(['bug']);
  let reads = 0;
  page.on('request', (request) => {
    reads += request.url().endsWith('/ui/api/labels') ? 1 : 0;
  });
  await importItems(yw.url, yw.adminToken, Array.from({ length: 40 }, (_, at) => ({ ref: `gh:acme/widgets#${at + 10}`, title: `Row ${at}` })));
  await labelItem(yw.url, yw.memberToken, seeded.working, ['bug']);
  await expect(kept(page).getByRole('listitem')).toContainText('On 1 item');
  expect(reads, 'the changes of one burst are read together').toBeLessThan(5);
});
