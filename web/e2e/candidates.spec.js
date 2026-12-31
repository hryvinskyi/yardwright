// @ts-check
/**
 * The candidates in a real browser: one is approved on the way from Now, words typed to decline one stay
 * while the page reads itself anew, and a page that nobody types on shows what somebody else decided, and
 * what no event tells of.
 */

import { approveCandidate, declineCandidate, leadPublication, letGoOfPublication, proposeCandidate } from './candidates-api.js';
import { expect, test } from './fixtures.js';
import { expectSameDocument, markDocument } from './same-document.js';
import { signIn } from './sign-in.js';

/**
 * The inspector, which holds the candidate that is open.
 * @param {import('@playwright/test').Page} page
 */
const inspector = (page) => page.locator('[data-region="inspector"]');

test('whoever may approve gets from Now to the candidate and approves it', async ({ page, yw }) => {
  await proposeCandidate(yw.url, yw.memberToken, '1');
  await signIn(page, yw.url, yw.adminToken);
  await expect(page.getByRole('heading', { name: '1 candidate waits for your approval' })).toBeVisible();
  await page.getByRole('main').getByRole('link', { name: '111111111111' }).click();
  await inspector(page).getByRole('button', { name: 'Approve' }).click();
  await expect(inspector(page).getByText('approved', { exact: true })).toBeVisible();
  await expect(inspector(page).getByRole('button', { name: 'Approve' })).toHaveCount(0);
  await expect(inspector(page).getByText('yw candidate publish 111111111111')).toBeVisible();
});

test('words typed to decline a candidate stay while something else changes', async ({ page, yw }) => {
  const id = await proposeCandidate(yw.url, yw.memberToken, '1');
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/candidates/${id}`);
  await inspector(page).getByText('Decline it').click();
  const why = inspector(page).getByRole('textbox', { name: 'Why', exact: true });
  await why.fill('Not on a Friday.');
  await proposeCandidate(yw.url, yw.memberToken, '2');
  await expect(page.getByRole('status').filter({ hasText: 'Something changed' })).toBeVisible();
  await expect(why).toHaveValue('Not on a Friday.');
  await inspector(page).getByRole('button', { name: 'Decline' }).click();
  await expect(inspector(page).getByText('declined', { exact: true })).toBeVisible();
  await expect(inspector(page).getByText('Not on a Friday.')).toBeVisible();
});

test('a page that nobody types on shows that somebody else declined the candidate', async ({ page, yw }) => {
  const id = await proposeCandidate(yw.url, yw.memberToken, '1');
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/candidates/${id}`);
  await expect(inspector(page).getByRole('button', { name: 'Approve' })).toBeVisible();
  await markDocument(page);
  await declineCandidate(yw.url, yw.adminToken, id, 'The invoices have to wait.');
  await expect(inspector(page).getByText('The invoices have to wait.')).toBeVisible();
  await expect(inspector(page).getByRole('button', { name: 'Approve' })).toHaveCount(0);
  await expectSameDocument(page);
});

test('a page that nobody types on shows that the process that published the candidate is gone', async ({ page, yw }) => {
  const id = await proposeCandidate(yw.url, yw.memberToken, '1');
  await approveCandidate(yw.url, yw.adminToken, id);
  await leadPublication(yw.url, yw.memberToken, id);
  await page.clock.install();
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/candidates/${id}`);
  await expect(inspector(page).getByText('Being published by')).toBeVisible();
  await letGoOfPublication(yw.url, yw.memberToken, id);
  await page.clock.fastForward(20_000);
  await expect(inspector(page).getByText('Being published by')).toHaveCount(0);
  await expect(inspector(page).getByText('Take it back')).toBeVisible();
});

/**
 * Opens an approved candidate, which is read again from time to time, and counts how often that happens.
 * @param {import('@playwright/test').Page} page
 * @param {{ url: string, adminToken: string, memberToken: string }} yw
 * @returns {Promise<() => number>}
 */
async function openApproved(page, yw) {
  const id = await proposeCandidate(yw.url, yw.memberToken, '1');
  await approveCandidate(yw.url, yw.adminToken, id);
  await page.clock.install();
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/candidates/${id}`);
  let read = 0;
  page.on('request', (request) => {
    read += new URL(request.url()).pathname === `/ui/candidates/${id}` ? 1 : 0;
  });
  return () => read;
}

test('the focus stays on what opens a decision and on what copies while the page is read again', async ({ page, yw }) => {
  const read = await openApproved(page, yw);
  for (const control of [inspector(page).getByText('Take it back'), inspector(page).getByRole('button', { name: 'Copy', exact: true })]) {
    await control.focus();
    const before = await control.elementHandle();
    await page.clock.fastForward(20_000);
    await expect.poll(async () => {
      await page.clock.runFor(1000);
      return before?.evaluate((element) => element.isConnected);
    }).toBe(false);
    await expect(control).toBeFocused();
  }
  expect(read()).toBeGreaterThan(1);
});

test('a page on which words are marked is not read again when nothing tells of a change', async ({ page, yw }) => {
  const read = await openApproved(page, yw);
  await inspector(page).getByRole('heading', { level: 2 }).selectText();
  await page.clock.fastForward(20_000);
  await page.clock.runFor(2000);
  expect(read()).toBe(0);
  await page.evaluate(() => document.getSelection()?.selectAllChildren(document.body));
  await page.clock.fastForward(20_000);
  await page.clock.runFor(2000);
  expect(read()).toBe(0);
});

test('words that somebody marks while the page is read again stay marked', async ({ page, yw }) => {
  await openApproved(page, yw);
  const marked = () => page.evaluate(() => String(document.getSelection()));
  /** @type {(value: null) => void} */
  let answer = () => {};
  const answered = new Promise((resolve) => {
    answer = resolve;
  });
  await page.route('**/ui/candidates/*', async (route) => {
    await answered;
    await route.continue();
  });
  const asked = page.waitForRequest('**/ui/candidates/*');
  await page.clock.fastForward(20_000);
  await page.clock.runFor(1000);
  await asked;
  await inspector(page).getByRole('heading', { level: 2 }).selectText();
  const words = await marked();
  const response = page.waitForResponse('**/ui/candidates/*');
  answer(null);
  await (await response).finished();
  await page.clock.runFor(1000);
  expect(words).not.toBe('');
  expect(await marked()).toBe(words);
  await expect(page.getByText('Something changed.')).toBeHidden();
});

test('words that somebody marks while a tab that shows again is read stay marked', async ({ page, yw }) => {
  await openApproved(page, yw);
  const marked = () => page.evaluate(() => String(document.getSelection()));
  /** @param {boolean} hidden */
  const hide = (hidden) => page.evaluate((value) => {
    Object.defineProperty(document, 'hidden', { value, configurable: true });
    document.dispatchEvent(new Event('visibilitychange'));
  }, hidden);
  /** @type {(value: null) => void} */
  let answer = () => {};
  const answered = new Promise((resolve) => {
    answer = resolve;
  });
  await page.route('**/ui/candidates/*', async (route) => {
    await answered;
    await route.continue();
  });
  await hide(true);
  await page.clock.fastForward(20_000);
  const asked = page.waitForRequest('**/ui/candidates/*');
  await hide(false);
  await page.clock.runFor(1000);
  await asked;
  await inspector(page).getByRole('heading', { level: 2 }).selectText();
  const words = await marked();
  const response = page.waitForResponse('**/ui/candidates/*');
  answer(null);
  await (await response).finished();
  await page.clock.runFor(1000);
  expect(words).not.toBe('');
  expect(await marked()).toBe(words);
});

test('a page on which somebody types is not read again when nothing tells of a change', async ({ page, yw }) => {
  const read = await openApproved(page, yw);
  await page.locator('[data-region="rail"]').getByRole('searchbox').focus();
  await page.clock.fastForward(20_000);
  await page.clock.runFor(2000);
  expect(read()).toBe(0);
  await inspector(page).getByText('Take it back').click();
  const why = inspector(page).getByRole('textbox', { name: 'Why, if you want to say it' });
  await why.fill('The invoices have to wait.');
  await page.clock.fastForward(20_000);
  await page.clock.runFor(2000);
  expect(read()).toBe(0);
  await why.fill('');
  await why.blur();
  await page.clock.fastForward(20_000);
  await expect.poll(read).toBeGreaterThan(0);
});
