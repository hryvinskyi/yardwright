// @ts-check
/**
 * Signing in with a link sent by mail: a member confirms their address and allows it in the settings, asks for
 * the link where they sign in, and comes with it to the page they were on the way to.
 */

import { expect, serverBinary, test } from './fixtures.js';
import { startMailServer } from './mail-server.js';
import { SENDS_MAIL, startServer } from './server-process.js';
import { pasteToken, signIn, signOut } from './sign-in.js';

/** The part of the settings about it. @param {import('@playwright/test').Page} page */
const part = (page) => page.getByRole('region', { name: 'Signing in by mail' });

/** Where the address is typed there. @param {import('@playwright/test').Page} page */
const address = (page) => part(page).getByRole('textbox', { name: 'Mail address' });

test('a member confirms their address, lets it sign them in, and signs in with the link that comes there', async ({ page }) => {
  const mail = await startMailServer();
  const yw = await startServer(serverBinary(), mail.settings);
  try {
    await signIn(page, yw.url, yw.memberToken);
    await page.goto(`${yw.url}/ui/settings`);
    await address(page).fill('bob@example.com');
    await part(page).getByRole('button', { name: 'Send me a code' }).click();
    await expect(part(page)).toContainText('A code went to bob@example.com.');
    const code = part(page).getByRole('textbox', { name: 'The code from the mail' });
    await expect(code).toBeFocused();
    const confirming = await mail.next();
    const [sent] = /\b[0-9A-Z]{10}\b/.exec(confirming.text) ?? [''];
    await code.fill('AAAAAAAAAA');
    await part(page).getByRole('button', { name: 'Confirm the address' }).click();
    await expect(part(page).getByRole('alert')).toContainText('That code is wrong.');
    await code.fill(sent);
    await part(page).getByRole('button', { name: 'Confirm the address' }).click();
    const allows = part(page).getByLabel('Sign me in with a link sent to this address');
    await expect(allows).toBeFocused();
    await expect(allows).not.toBeChecked();
    await allows.check();
    await expect(allows).toBeEnabled();
    await page.reload();
    await expect(allows).toBeChecked();
    await expect(part(page)).toContainText('bob@example.com is confirmed.');
    await signOut(page, yw.url);

    await page.goto(`${yw.url}/ui/kanban?new=1`);
    await page.getByLabel('Your mail address').fill('Bob@Example.com');
    await page.getByRole('button', { name: 'Send me a link' }).click();
    await expect(page.getByRole('status')).toContainText('If a member here signs in with Bob@Example.com, a link is on its way there.');
    const { to, text } = await mail.next();
    expect(to).toBe('bob@example.com');
    const link = /^https:\S+$/m.exec(text)?.[0] ?? '';
    expect(link.startsWith(`${SENDS_MAIL.YW_PUBLIC_URL}/ui/enter?by=mail`)).toBe(true);
    await page.goto(link.replace(SENDS_MAIL.YW_PUBLIC_URL, yw.url));
    await expect(page.getByRole('main')).toContainText('signs this browser in as Bob Example (bob).');
    await expect(page.getByRole('main')).toContainText('Go on only if you asked for the link yourself');
    await page.getByRole('button', { name: 'Sign in' }).click();
    await page.waitForURL(`${yw.url}/ui/kanban?new=1`);
    await expect(page.getByText('Signed in as bob')).toBeVisible();

    // The link works once. In a browser that is signed in, the way to another one is the page to sign in.
    await page.goto(link.replace(SENDS_MAIL.YW_PUBLIC_URL, yw.url));
    await page.getByRole('link', { name: 'Go to the page to sign in' }).click();
    await expect(page.getByLabel('Your mail address')).toBeVisible();
    expect(new URL(page.url()).searchParams.get('next')).toBe('/ui/kanban?new=1');
  } finally {
    await yw.stop();
    await mail.stop();
  }
});

test('whoever signed in long ago is led to sign in again before they set an address, and back', async ({ page }) => {
  const yw = await startServer(serverBinary(), SENDS_MAIL);
  try {
    await signIn(page, yw.url, yw.memberToken);
    await page.goto(`${yw.url}/ui/settings#settings-mail`);
    await address(page).fill('bob@example.com');
    await page.route('**/ui/api/me/mail', async (route) => {
      if (route.request().method() === 'PUT') {
        await route.fulfill({ status: 403, json: { error: { code: 'sign_in_again', message: 'You signed in too long ago.', details: {} } } });
        return;
      }
      const answer = await route.fetch();
      await route.fulfill({ response: answer, json: { ...await answer.json(), may_change: false } });
    });
    await part(page).getByRole('button', { name: 'Send me a code' }).click();
    await expect(part(page)).toContainText('only within 15 minutes after you signed in');
    await expect(address(page)).toHaveCount(0);
    await expect(part(page).getByRole('group', { name: 'Signing in by mail' })).toBeFocused();
    await page.unroute('**/ui/api/me/mail');
    await part(page).getByRole('link', { name: 'Sign in again' }).click();
    await pasteToken(page, yw.memberToken);
    await page.waitForURL(`${yw.url}/ui/settings#settings-mail`);
    await expect(address(page)).toBeVisible();
  } finally {
    await yw.stop();
  }
});

test('an address read again in the background takes no focus, unless what had it is gone', async ({ page }) => {
  const yw = await startServer(serverBinary(), SENDS_MAIL);
  try {
    await signIn(page, yw.url, yw.memberToken);
    let mayChange = true;
    await page.route('**/ui/api/me/mail', async (route) => {
      const answer = await route.fetch();
      await route.fulfill({
        response: answer,
        json: { ...await answer.json(), state: 'confirmed', address: 'bob@example.com', signs_in: true, may_change: mayChange },
      });
    });
    await page.goto(`${yw.url}/ui/settings`);
    const another = part(page).getByRole('button', { name: 'Another address…' });
    const signedInLongAgo = part(page).getByText('only within 15 minutes after you signed in');
    const comesBack = () => page.evaluate(() => { document.dispatchEvent(new Event('visibilitychange')); });
    await expect(another).toHaveCount(1);

    mayChange = false;
    await comesBack();
    await expect(signedInLongAgo).toHaveCount(1);
    expect(await page.evaluate(() => document.activeElement === document.body)).toBe(true);

    mayChange = true;
    await comesBack();
    await another.focus();
    mayChange = false;
    await comesBack();
    await expect(signedInLongAgo).toHaveCount(1);
    await expect(part(page).getByLabel('Sign me in with a link sent to this address')).toBeFocused();
  } finally {
    await yw.stop();
  }
});

test('where nobody signs in by mail no page speaks of it: neither without a mail server nor where the operator turned it off', async ({ page }) => {
  for (const settings of [{}, { ...SENDS_MAIL, YW_MAIL_SIGN_IN: 'off' }]) {
    const yw = await startServer(serverBinary(), settings);
    try {
      await page.goto(`${yw.url}/ui/login`);
      await expect(page.getByLabel('Paste your token')).toBeVisible();
      await expect(page.getByLabel('Your mail address')).toHaveCount(0);
      await signIn(page, yw.url, yw.memberToken);
      await page.route('**/ui/api/me/mail', (route) => route.abort());
      await page.goto(`${yw.url}/ui/settings`);
      await expect(page.getByRole('region', { name: 'Labels' })).toBeVisible();
      await expect(part(page)).toHaveCount(0);
      await page.unroute('**/ui/api/me/mail');
      expect(await (await page.request.get(`${yw.url}/ui/api/me/mail`)).json()).toMatchObject({ offered: false });
    } finally {
      await yw.stop();
    }
  }
});
