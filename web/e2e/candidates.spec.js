// @ts-check
/**
 * The candidates in a real browser: one is approved on the way from Now, words typed to decline one stay
 * while the page reads itself anew, and a page that nobody types on shows what somebody else decided.
 */

import { expect, test } from './fixtures.js';
import { expectSameDocument, markDocument } from './same-document.js';
import { signIn } from './sign-in.js';
import { declineCandidate, proposeCandidate } from './yw-api.js';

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
