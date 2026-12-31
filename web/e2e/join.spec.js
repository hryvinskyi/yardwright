// @ts-check
/**
 * Joining a project with the link of an invitation: an admin makes it on the page of the project, and
 * whoever opens it becomes a member, is shown their token once and is signed in.
 */

import { expect, serverBinary, test } from './fixtures.js';
import { SENDS_MAIL, startServer } from './server-process.js';
import { signIn } from './sign-in.js';
import { changeRole } from './yw-api.js';

/** @typedef {import('@playwright/test').Page} Page */

/** @param {Page} page */
const invitations = (page) => page.getByRole('region', { name: 'Invitations' });

/** @param {Page} page */
const newLink = (page) => page.getByRole('dialog', { name: 'The link of the invitation' });

/**
 * Has an admin make a link on the page of the project, and answers it.
 * @param {Page} page a page of an admin
 * @param {string} url
 * @param {{ role?: string, email?: string }} [asked]
 */
async function invite(page, url, { role = 'Member', email } = {}) {
  await page.goto(`${url}/ui/project`);
  await page.getByRole('button', { name: 'Invite…' }).click();
  await page.getByRole('radio', { name: role }).check();
  if (email !== undefined) {
    await page.getByLabel('Mail the link to').fill(email);
  }
  await page.getByRole('button', { name: 'Make the link' }).click();
  return newLink(page).getByText(/\/ui\/join#/).innerText();
}

/** The handles of the project's people. @param {string} url @param {string} token @returns {Promise<string[]>} */
async function handles(url, token) {
  const answer = await fetch(`${url}/v1/members`, { headers: { authorization: `Bearer ${token}` } });
  const { members } = /** @type {{ members: { handle: string }[] }} */ (await answer.json());
  return members.map(({ handle }) => handle);
}

/** Fills in the form and sends it. @param {Page} page @param {string} handle */
async function join(page, handle) {
  await page.getByLabel('Handle').fill(handle);
  await page.getByLabel('Name', { exact: true }).fill('Carol Example');
  await page.getByRole('button', { name: 'Join' }).click();
}

test('whoever opens the link joins with it, sees their token once and is on the board without typing it', async ({ page, browser, yw }) => {
  await signIn(page, yw.url, yw.adminToken);
  const link = await invite(page, yw.url);
  await newLink(page).getByRole('button', { name: 'I have it' }).click();
  await expect(invitations(page).getByRole('listitem')).toContainText('By link');
  const secret = new URL(link).hash.slice(1);
  expect(await page.content()).not.toContain(secret);

  const elsewhere = await browser.newContext();
  const theirs = await elsewhere.newPage();
  await theirs.goto(link);
  await expect(theirs.getByRole('heading', { name: 'Join widgets' })).toBeVisible();
  await expect(theirs.getByRole('main')).toContainText('Alice Example (alice) invites you as a member.');
  expect(theirs.url()).toBe(`${yw.url}/ui/join`);

  // A refusal is said at its field, and what was typed stays.
  await join(theirs, 'bob');
  await expect(theirs.getByLabel('Handle')).toBeFocused();
  await expect(theirs.getByLabel('Handle')).toHaveAccessibleDescription(/taken/);
  await expect(theirs.getByLabel('Name', { exact: true })).toHaveValue('Carol Example');
  await theirs.getByLabel('Handle').fill('carol');
  await theirs.keyboard.press('Enter');

  await expect(theirs.getByRole('heading', { name: 'You joined widgets' })).toBeFocused();
  const token = await theirs.getByText(/^yw_/).innerText();
  const kept = await theirs.evaluate(() => [
    window.location.href, ...Object.values(window.sessionStorage), ...Object.values(window.localStorage),
    ...Array.from(document.querySelectorAll('*'), (element) => Array.from(element.attributes, ({ value }) => value).join('\n')),
  ].join('\n'));
  expect(kept).not.toContain(token);
  expect(kept).not.toContain(secret);
  await theirs.getByRole('link', { name: 'Open the board' }).click();
  await expect(theirs.getByRole('button', { name: 'New item' }).first()).toBeVisible();
  await expect(theirs.getByText('Signed in as carol')).toBeVisible();
  expect(await theirs.content()).not.toContain(token);

  // The page of the admin follows: the link is used up, and its person is in the list.
  await expect(invitations(page)).toContainText('Nobody is invited now.');
  await expect(page.locator('.project-page').getByRole('region', { name: 'People' })).toContainText('Carol Example');
  await elsewhere.close();
});

test('a link that was withdrawn lets nobody join, and one pasted over it does', async ({ page, browser, yw }) => {
  await signIn(page, yw.url, yw.adminToken);
  const dead = await invite(page, yw.url);
  await newLink(page).getByRole('button', { name: 'I have it' }).click();
  await invitations(page).getByRole('button', { name: 'Withdraw' }).press('Enter');
  await expect(invitations(page)).toContainText('The invitation is withdrawn.');
  await expect(invitations(page)).toContainText('Nobody is invited now.');
  await expect(page.getByRole('button', { name: 'Invite…' })).toBeFocused();
  const live = await invite(page, yw.url, { role: 'Admin' });

  const elsewhere = await browser.newContext();
  const theirs = await elsewhere.newPage();
  await theirs.goto(dead);
  await expect(theirs.getByRole('main')).toContainText('This link lets nobody join.');
  await theirs.goto(live);
  await expect(theirs.getByRole('main')).toContainText('invites you as an admin, who manages the project');

  await theirs.reload();
  await expect(theirs.getByRole('main')).toContainText('Open the link of your invitation again');
  await elsewhere.close();
});

test('whoever is signed in in the browser is signed out only when the person says so', async ({ page, yw }) => {
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban?new=1`);
  await page.getByRole('dialog', { name: 'New item' }).getByLabel('Title').fill('Weigh a parcel');
  const link = await invite(page, yw.url);
  await page.goto(link);
  await expect(page.getByRole('main')).toContainText('In this browser alice of widgets is signed in. What they typed in this tab');
  await join(page, 'carol');
  await expect(page.getByLabel('Sign alice out here')).toBeFocused();
  expect(await handles(yw.url, yw.adminToken)).toEqual(['alice', 'bob']);
  await page.getByLabel('Sign alice out here').check();
  expect(await page.evaluate(() => Object.values(sessionStorage).join('\n'))).toContain('Weigh a parcel');
  await page.getByRole('button', { name: 'Join' }).click();
  await expect(page.getByRole('heading', { name: 'You joined widgets' })).toBeVisible();
  expect(await page.evaluate(() => Object.values(sessionStorage).join('\n'))).not.toContain('Weigh a parcel');
  await page.getByRole('link', { name: 'Open the board' }).click();
  await expect(page.getByText('Signed in as carol')).toBeVisible();
});

test('a join whose answer is lost makes one member, who gets a token that works', async ({ page, browser, yw }) => {
  await signIn(page, yw.url, yw.adminToken);
  const link = await invite(page, yw.url);
  const elsewhere = await browser.newContext();
  const theirs = await elsewhere.newPage();
  await theirs.route('**/ui/api/join', async (route) => {
    await route.fetch();
    await route.abort();
  }, { times: 1 });
  await theirs.goto(link);
  await join(theirs, 'carol');
  await expect(theirs.getByRole('heading', { name: 'You joined widgets' })).toBeVisible();
  const token = await theirs.getByText(/^yw_/).innerText();
  expect(await handles(yw.url, token)).toEqual(['alice', 'bob', 'carol']);
  await elsewhere.close();
});

test('the link of an invitation is shown until the person has it, also once they are no admin any more', async ({ page, yw }) => {
  await signIn(page, yw.url, yw.adminToken);
  const link = await invite(page, yw.url);
  await changeRole(yw.url, yw.adminToken, 'bob', 'admin');
  await changeRole(yw.url, yw.memberToken, 'alice', 'member');
  await expect(invitations(page)).toHaveCount(0);
  await expect(newLink(page)).toContainText(link);
  await newLink(page).getByRole('button', { name: 'I have it' }).click();
  await expect(newLink(page)).toHaveCount(0);
});

test('an invitation that could not be mailed says why, and its link is shown all the same', async ({ page }) => {
  const yw = await startServer(serverBinary(), SENDS_MAIL);
  try {
    await signIn(page, yw.url, yw.adminToken);
    const link = await invite(page, yw.url, { email: 'dave@example.com' });
    expect(link).toContain('#yw_');
    await expect(newLink(page)).toContainText('The mail to dave@example.com was not sent: the mail server did not answer.');
    await newLink(page).getByRole('button', { name: 'I have it' }).click();
    await expect(invitations(page).getByRole('listitem')).toContainText('dave@example.com');
  } finally {
    await yw.stop();
  }
});

test('whoever joins where the server sends mail is led to where they can set their address at once', async ({ page, browser }) => {
  const yw = await startServer(serverBinary(), SENDS_MAIL);
  const elsewhere = await browser.newContext();
  try {
    await signIn(page, yw.url, yw.adminToken);
    const link = await invite(page, yw.url);
    const theirs = await elsewhere.newPage();
    await theirs.goto(link.replace(SENDS_MAIL.YW_PUBLIC_URL, yw.url));
    await join(theirs, 'carol');
    await theirs.getByRole('link', { name: 'confirm your mail address' }).click();
    const settings = theirs.getByRole('region', { name: 'Signing in by mail' });
    await expect(settings.getByRole('textbox', { name: 'Mail address' })).toBeVisible();
  } finally {
    await elsewhere.close();
    await yw.stop();
  }
});
