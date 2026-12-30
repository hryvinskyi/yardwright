// @ts-check
/**
 * Signing a browser in with the link that a member's terminal makes: one press where nobody is signed in,
 * no question where the same member is, and an agreement where it would sign out somebody else.
 */

import { expect, test } from './fixtures.js';
import { signIn } from './sign-in.js';
import { signInLink } from './yw-api.js';

test('a link signs the browser in with one press, leads to its page, and is of no use after that', async ({ page, browser, yw }) => {
  const link = await signInLink(yw.url, yw.memberToken, '/ui/agents?view=runs');
  await page.goto(link);
  await expect(page.getByRole('heading', { name: 'Sign in to widgets' })).toBeVisible();
  await expect(page.getByRole('main')).toContainText('signs this browser in as Bob Example (bob).');
  expect(page.url()).toBe(link.split('#')[0]);
  await page.getByRole('button', { name: 'Sign in' }).click();
  await page.waitForURL(`${yw.url}/ui/agents?view=runs`);
  await expect(page.getByText('Signed in as bob')).toBeVisible();

  // Whoever is signed in as the same member already is asked nothing.
  await page.goto(await signInLink(yw.url, yw.memberToken, '/ui/kanban'));
  await page.waitForURL(`${yw.url}/ui/kanban`);
  await expect(page.getByText('Signed in as bob')).toBeVisible();

  const elsewhere = await browser.newContext();
  const theirs = await elsewhere.newPage();
  await theirs.goto(link);
  await expect(theirs.getByRole('main')).toContainText('This link signs nobody in any more.');
  await theirs.goto(await signInLink(yw.url, yw.memberToken, '/ui/kanban'));
  await expect(theirs.getByRole('heading', { name: 'Sign in to widgets' })).toBeVisible();
  await theirs.reload();
  await expect(theirs.getByRole('main')).toContainText('For another link, run yw open again.');
  await theirs.getByRole('link', { name: 'Sign in with your token' }).click();
  await expect(theirs.getByLabel('Paste your token')).toBeVisible();
  await elsewhere.close();
});

test('whoever is signed in in the browser gives way to the member of a link only when the person says so', async ({ page, yw }) => {
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/kanban?new=1`);
  await page.getByRole('dialog', { name: 'New item' }).getByLabel('Title').fill('Weigh a parcel');
  const bobs = await page.context().cookies();
  await page.goto(await signInLink(yw.url, yw.adminToken, '/ui/kanban'));
  const main = page.getByRole('main');
  await expect(main).toContainText('signs this browser in as Alice Example (alice).');
  await expect(main).toContainText('In this browser bob of widgets is signed in. What they typed in this tab');
  await page.getByRole('button', { name: 'Sign in' }).click();
  await expect(page.getByLabel('Sign bob out here')).toBeFocused();
  const isLive = async () => (await page.request.get(`${yw.url}/ui/session`)).status() === 204;
  expect(await isLive()).toBe(true);

  await page.getByLabel('Sign bob out here').check();
  await page.getByRole('button', { name: 'Sign in' }).click();
  await page.waitForURL(`${yw.url}/ui/kanban`);
  await expect(page.getByText('Signed in as alice')).toBeVisible();
  expect(await page.evaluate(() => Object.values(sessionStorage).join('\n'))).not.toContain('Weigh a parcel');
  await page.context().clearCookies();
  await page.context().addCookies(bobs);
  expect(await isLive()).toBe(false);
});
