// @ts-check
/** What the scripts say on a page that is drawn in Ukrainian, in a real browser. */

import { expect, test } from './fixtures.js';
import { CHECKOUT, MACHINE } from './run-machine.js';
import { TITLES, seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';
import { hearAll, importItems, startRun } from './yw-api.js';

/** Signs bob in, whose pages are in Ukrainian from then on. @param {import('@playwright/test').Page} page @param {import('./server-process.js').RunningServer} yw */
async function signInUkrainian(page, yw) {
  await signIn(page, yw.url, yw.memberToken);
  await page.context().addCookies([{ name: 'yw_language', value: 'uk', url: yw.url }]);
}

test('how long ago something was is told in one language', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, queued, 'alice-laptop', 'r-0123456789ab');
  await report({ state: 'implementing' });
  await signInUkrainian(page, yw);

  await page.goto(`${yw.url}/ui/agents`);
  await expect(page.getByRole('listitem').filter({ hasText: TITLES.queued })).toContainText(/початок: \S+ · щойно(?! ago)/);

  await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#40', title: 'Export orders' }]);
  await page.goto(`${yw.url}/ui/kanban?view=list`);
  await expect(page.locator('.age[title^="Створено"]').first()).toHaveText('нова');
});

test('what a machine lacks to open a pull request is a sentence of one language', async ({ page, yw }) => {
  await hearAll(yw.url, yw.memberToken, CHECKOUT, MACHINE, { lacks: ['forge_tool'] });
  await signInUkrainian(page, yw);

  await page.goto(`${yw.url}/ui/`);
  await expect(page.getByText('alice-laptop слухає, але gh там не встановлено. Встановіть там GitHub CLI, потім виконайте:')).toBeVisible();
  await page.goto(`${yw.url}/ui/settings`);
  await expect(page.getByText('Там не встановлено gh, тому прогін не зміг би відкрити свій pull request. Встановіть там GitHub CLI, потім виконайте:')).toBeVisible();
});
