// @ts-check
/**
 * The pages in Ukrainian, in a real browser: a person chooses the language in the settings, in the words of that
 * language, and what the scripts say on a page is in the language that the server drew it in.
 */

import { expect, test } from './fixtures.js';
import { askFromRun, hearAll, startRun, takeOrder } from './machine-api.js';
import { CHECKOUT, MACHINE } from './run-machine.js';
import { TITLES, seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';
import { offeringStarts } from './starts-machine.js';
import { applySettings, claimFrom, importItems, postMessage, startThread, widgetsSettings } from './yw-api.js';

/** Signs bob in, whose pages are in Ukrainian from then on. @param {import('@playwright/test').Page} page @param {import('./server-process.js').RunningServer} yw */
async function signInUkrainian(page, yw) {
  await signIn(page, yw.url, yw.memberToken);
  await page.context().addCookies([{ name: 'yw_language', value: 'uk', url: yw.url }]);
}

/**
 * What is written with Latin letters in every language: names, what a person typed, words that the team keeps, and
 * what the history says for readers of all of them.
 */
const SAME_IN_BOTH = [
  /Run r-\w+ waits for the answers to its questions in a note \(turn \d+\)/g,
  /\br-[0-9a-f]{12}\b/g,
  /\bCtrl\b/g,
  /\b(?:Yardwright|GitHub|Telegram|QA|yw|alice-laptop|alice|bob|widgets|api|web|billing|search|main|pull request|AL|BO)\b/g,
];

/**
 * A part of a page is in Ukrainian alone, and nothing of it lies beyond the sides of the screen.
 * @param {import('@playwright/test').Locator} shown
 */
async function isUkrainianAndFits(shown) {
  const text = SAME_IN_BOTH.reduce((left, same) => left.replaceAll(same, ''), await shown.innerText());
  expect(text.match(/[A-Za-z]{2,}[^\n]*/g) ?? []).toEqual([]);
  const beyond = await shown.evaluate((box) => Array.from(box.querySelectorAll('button, a, input, select, textarea'))
    .filter((one) => one instanceof HTMLElement && one.checkVisibility() && one.getClientRects().length > 0)
    .filter((one) => one.getBoundingClientRect().right > document.documentElement.clientWidth || one.getBoundingClientRect().left < 0)
    .map((one) => one.outerHTML.slice(0, 120)));
  expect(beyond).toEqual([]);
}

test('on a phone, from the board to a started run and the answer to its question, every word is Ukrainian and in reach', async ({ page, yw }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await applySettings(yw.url, yw.adminToken, widgetsSettings());
  const [item] = await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#42', title: '42', priority: 1, areas_hint: ['api:billing'] }]);
  if (item === undefined) {
    throw new Error('the import made no item');
  }
  const machine = await offeringStarts(yw.url, yw.memberToken);
  await signInUkrainian(page, yw);
  await page.goto(`${yw.url}/ui/kanban`);
  await expect(page.getByRole('link', { name: /widgets#42/ }).first()).toBeVisible();
  await isUkrainianAndFits(page.locator('.app'));

  await page.goto(`${yw.url}/ui/kanban/items/${item}`);
  const sheet = page.getByRole('dialog', { name: 'Задача widgets#42', exact: true });
  await isUkrainianAndFits(sheet);
  await sheet.getByRole('button', { name: 'Взяти…' }).click();
  const form = page.getByRole('dialog', { name: 'Взяти widgets#42', exact: true });
  await expect(form.getByRole('radio', { name: 'alice-laptop · api' })).toBeVisible();
  await isUkrainianAndFits(form);
  await form.getByRole('button', { name: 'Взяти', exact: true }).click();
  await expect(form).toHaveCount(0);
  await expect.poll(() => machine.orders.length).toBe(1);
  const [order] = machine.orders;
  if (order === undefined) {
    throw new Error('the machine was asked for nothing');
  }
  const run = 'r-0123456789ab';
  await takeOrder(yw.url, yw.memberToken, order.id, CHECKOUT, run);
  const report = await startRun(yw.url, yw.memberToken, item, 'alice-laptop', run);
  await report({ state: 'waiting_for_answer', machine: MACHINE });
  await askFromRun(yw.url, yw.memberToken, item, run, '1?');
  await machine.stop();

  await page.goto(`${yw.url}/ui/kanban/items/${item}`);
  await expect(sheet.getByRole('link', { name: 'Відповісти' }).first()).toBeVisible();
  await isUkrainianAndFits(sheet);
  await sheet.getByRole('link', { name: 'Відповісти' }).first().click();
  await isUkrainianAndFits(page.locator('.app'));
  await page.getByRole('textbox').first().fill('2');
  await page.getByRole('button', { name: 'Надіслати відповідь' }).click();
  await expect(page.getByText('Відповідь збережено', { exact: true })).toBeVisible();
  await isUkrainianAndFits(page.locator('.app'));
});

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

test('a person chooses the language in its own words, and the page at hand follows once they ask', async ({ page, yw }) => {
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/settings`);
  await page.getByRole('radio', { name: 'Українська' }).check();
  await expect(page.getByRole('status').filter({ hasText: 'Сторінки, які ви відкриєте далі, будуть українською.' })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Settings', level: 1 })).toBeVisible();

  await page.getByRole('button', { name: 'Показати українською й цю' }).click();
  await expect(page.getByRole('heading', { name: 'Налаштування', level: 1 })).toBeVisible();
  await expect(page.getByRole('radio', { name: 'Українська' })).toBeChecked();
  await expect(page.locator('html')).toHaveAttribute('lang', 'uk');
  await page.goto(`${yw.url}/ui/claims`);
  await expect(page.getByRole('heading', { name: 'Взяті задачі', level: 1 })).toBeVisible();

  await page.goto(`${yw.url}/ui/settings`);
  await page.getByRole('radio', { name: 'Яку просить браузер' }).check();
  await page.getByRole('button', { name: 'Показати нею й цю' }).click();
  await expect(page.getByRole('heading', { name: 'Settings', level: 1 })).toBeVisible();
  await expect(page.getByRole('radio', { name: 'As the browser asks' })).toBeChecked();
});

test('an open page goes on in its language after another one was chosen elsewhere', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await signInUkrainian(page, yw);
  await page.goto(`${yw.url}/ui/claims`);
  const claims = page.locator('.app');
  await expect(claims).not.toContainText(TITLES.queued);

  await page.context().addCookies([{ name: 'yw_language', value: 'en', url: yw.url }]);
  await claimFrom(yw.url, yw.adminToken, queued, 'alice-laptop');
  await expect(claims).toContainText(TITLES.queued);
  await expect(claims, 'what the page read of itself again').not.toContainText(/\b(?:Claims|Holder|Areas|Turn|Settings)\b/);

  await page.reload();
  await expect(page.getByRole('heading', { name: 'Claims', level: 1 })).toBeVisible();
});

test('an urgent message that arrives while its conversation is open is told and acknowledged in Ukrainian', async ({ page, yw }) => {
  const thread = await startThread(yw.url, yw.adminToken, { subject: 'Staging is down', to: ['bob'], body: 'Looking.' });
  await signInUkrainian(page, yw);
  await page.goto(`${yw.url}/ui/inbox/${thread}`);
  await expect(page.getByText('Looking.')).toBeVisible();

  const id = await postMessage(yw.url, yw.adminToken, thread, 'Do not deploy.', { importance: 'urgent', ack_required: true });
  const message = page.locator(`#m-${id}`);
  await expect(message.getByText('терміново', { exact: true })).toBeVisible();
  await message.getByRole('button', { name: 'Підтвердити' }).click();
  await expect(message.locator('[data-ack-member="bob"]')).toHaveText(/bob \(ви\): підтверджено \S+$/);
  await expect(page.locator('.app'), 'no word of the frame, the list or the conversation is left in English').not.toContainText(/\b(?:Inbox|Acknowledge|waiting|unread|Reply|Settings|Claims)\b/);
});
