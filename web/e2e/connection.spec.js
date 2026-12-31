// @ts-check
/**
 * What a page does without its server, in a real browser against the real one: it says from when what it
 * shows is, sends nothing, and leaves what is typed where it is; once the server is back it shows the work
 * as it is by then and sends again. A page whose stream does not open goes on working and says that it does
 * not follow the work; read again, it shows what an open conversation missed as well. A stream that is open and
 * brings nothing is opened anew. An answer that is lost on its way makes nothing twice. A conversation and a
 * list that the server draws stay on the screen where the browser would leave them for its own error.
 */

import { expect, test } from './fixtures.js';
import { listenForRuns } from './machine-api.js';
import { expectSameDocument, markDocument } from './same-document.js';
import { TITLES, seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';
import { CHECKOUTS, ackMessage, addMember, claimFrom, importItems, postMessage, startThread } from './yw-api.js';

/** @typedef {import('@playwright/test').Page} Page */

const MAC = { id: '00000000000000000000000000000a11', host: 'alice-mac' };

/** How long the page may take to say that something is wrong, or that it is not any more. */
const SOON = { timeout: 15_000 };

/** What the page says of its connection. @param {Page} page */
const strip = (page) => page.locator('[data-connection]');

/** @param {Page} page @param {string} title */
const card = (page, title) => page.getByRole('article').filter({ hasText: title });

/** @param {Page} page @param {string} name */
const column = (page, name) => page.getByRole('region', { name });

/** What the page sends that changes something, from now on. @param {Page} page */
function watchChanges(page) {
  /** @type {string[]} */
  const sent = [];
  page.on('request', (request) => {
    if (request.method() !== 'GET') {
      sent.push(`${request.method()} ${new URL(request.url()).pathname}`);
    }
  });
  return sent;
}

test('without its server the board says from when it is and sends nothing, and goes on where the person was once the server is back', async ({ page, context, yw }) => {
  const seeded = await seedWidgets(yw);
  await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#4', title: 'Export orders', areas_hint: ['api:search'] }]);
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/kanban`);
  await expect(card(page, 'Export orders')).toBeVisible();
  await markDocument(page);
  const sent = watchChanges(page);

  await context.setOffline(true);
  await expect(strip(page)).toHaveText(/^Not connected\. This is how it was at \d\d:\d\d\. Reconnecting…$/, SOON);
  await claimFrom(yw.url, yw.adminToken, seeded.queued, 'alice-laptop');

  await card(page, 'Export orders').dragTo(column(page, 'Working'));
  const claim = page.getByRole('dialog', { name: 'Claim widgets#4' });
  const send = claim.getByRole('button', { name: 'Claim', exact: true });
  await expect(send).toHaveAccessibleDescription(/Not connected/);
  await send.press('Enter');
  await page.keyboard.press('Escape');
  await card(page, TITLES.review).getByRole('button', { name: 'Actions for widgets#2' }).click();
  await page.getByRole('menuitem', { name: 'Move…' }).click();
  await page.getByRole('menuitem', { name: /^QA/ }).click();
  const move = page.getByRole('dialog');
  await move.getByLabel('Why').fill('See the pull request');
  await move.getByRole('button', { name: 'Hand it over' }).press('Enter');
  await expect(move).toBeVisible();
  expect(sent).toEqual([]);
  await expect(column(page, 'Working')).not.toContainText(TITLES.queued);

  await context.setOffline(false);
  await expect(strip(page)).toBeEmpty(SOON);
  await expect(column(page, 'Working'), 'the board is read again before anything can be sent').toContainText(TITLES.queued);
  await expect(move.getByLabel('Why')).toHaveValue('See the pull request');
  await move.getByRole('button', { name: 'Hand it over' }).click();
  await expect(column(page, 'QA')).toContainText(TITLES.review);
  await expectSameDocument(page);
});

test('a start whose answer was lost with the connection is found on the page once the server is back, and cannot be sent again', async ({ page, context, yw }) => {
  await seedWidgets(yw);
  const { url, adminToken: token } = yw;
  const [exported = 0] = await importItems(url, token, [{ ref: 'gh:acme/widgets#4', title: 'Export orders', areas_hint: ['api:search'] }]);
  await listenForRuns(url, token, CHECKOUTS.alice, MAC);
  await signIn(page, url, token);
  await page.goto(`${url}/ui/kanban/items/${exported}`);
  await page.getByRole('dialog', { name: 'Item widgets#4' }).getByRole('button', { name: 'Claim it…' }).click();
  const form = page.getByRole('dialog', { name: 'Claim widgets#4' });
  const send = form.getByRole('button', { name: 'Claim', exact: true });
  await expect(form.getByRole('radio', { name: 'My agents' })).toBeChecked();
  await expect(send).toBeEnabled();

  await page.route('**/ui/api/run-orders', async (route) => {
    await route.fetch();
    await context.setOffline(true);
    await route.abort();
  }, { times: 1 });
  await send.click();
  await expect(strip(page)).toContainText('Not connected.', SOON);
  await context.setOffline(false);
  await expect(strip(page)).toBeEmpty(SOON);
  await expect(form.getByRole('status')).toContainText('alice-mac is asked to start it already.');
  await expect(send).toBeDisabled();
  expect(await listenForRuns(url, token, CHECKOUTS.alice, MAC)).toHaveLength(1);
});

test('a board whose events do not arrive works, and says that it does not follow the work', async ({ page, yw }) => {
  await seedWidgets(yw);
  await page.route('**/ui/events/stream*', (route) => route.fulfill({ status: 503 }));
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/kanban`);
  await expect(strip(page)).toContainText('This page does not follow the work by itself.', SOON);

  await card(page, TITLES.review).getByRole('button', { name: 'Actions for widgets#2' }).click();
  await page.getByRole('menuitem', { name: 'Move…' }).click();
  await page.getByRole('menuitem', { name: /^QA/ }).click();
  await page.getByLabel('Why').fill('See the pull request');
  await page.getByRole('button', { name: 'Hand it over' }).click();
  await expect(column(page, 'QA')).toContainText(TITLES.review);

  await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#4', title: 'Export orders' }]);
  await strip(page).getByRole('button', { name: 'Read it again' }).click();
  await expect(card(page, 'Export orders')).toBeVisible();

  await page.unroute('**/ui/events/stream*');
  await expect(strip(page)).toBeEmpty({ timeout: 40_000 });
});

test('the window of an item reads the whole page again when it is asked to, also what lies under the window', async ({ page, yw }) => {
  const { review } = await seedWidgets(yw);
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/kanban/items/${review}`);
  const window = page.getByRole('dialog', { name: 'Item widgets#2' });
  await expect(window).toContainText(TITLES.review);

  const frame = `**/ui/kanban/items/${review}`;
  await page.route(frame, (route) => route.fulfill({ status: 500 }));
  await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#4', title: 'Export orders' }]);
  const again = window.getByRole('button', { name: 'Read it again' });
  await expect(again).toBeVisible(SOON);
  await page.unroute(frame);
  await again.click();
  await expect(again).toHaveCount(0, SOON);
  await expect(strip(page)).toBeEmpty();
});

test('a conversation whose events do not arrive takes what it missed when the page is read again, and leaves a reply alone', async ({ page, yw }) => {
  const { thread } = await seedWidgets(yw);
  const asked = await postMessage(yw.url, yw.memberToken, thread, 'No merges until noon.', { ack_required: true });
  await page.route('**/ui/events/stream*', (route) => route.fulfill({ status: 503 }));
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/inbox/${thread}`);
  await expect(strip(page)).toContainText('This page does not follow the work by itself.', SOON);
  await markDocument(page);
  const field = page.getByRole('textbox', { name: 'Message' });
  await field.fill('Yes, go ahead.');

  await ackMessage(yw.url, yw.adminToken, asked);
  const missed = await postMessage(yw.url, yw.adminToken, thread, 'Noon is *fine*.');
  await strip(page).getByRole('button', { name: 'Read it again' }).click();
  await expect(page.locator('[data-messages] > li').last()).toHaveAttribute('id', `m-${missed}`);
  await expect(page.locator(`#m-${missed} em`), 'its marks are drawn').toHaveText('fine');
  await expect(page.locator(`#m-${asked} [data-ack-member="alice"]`)).toHaveText(/alice acked \S+$/);
  await expect(page.getByText('1 new message', { exact: false })).toBeVisible();
  await expect(field).toHaveValue('Yes, go ahead.');
  await expectSameDocument(page);
});

test('an acknowledgement that was missed is written into its message, and the focus in it stays', async ({ page, context, yw }) => {
  const carol = await addMember(yw.url, yw.adminToken, 'carol');
  const thread = await startThread(yw.url, yw.adminToken, { subject: 'The freeze', to: ['bob', 'carol'], body: 'No merges until noon.', ack_required: true });
  await page.route('**/ui/events/stream*', (route) => route.fulfill({ status: 503 }));
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/inbox/${thread}`);
  const message = page.locator('[data-messages] > li');
  const ack = message.getByRole('button', { name: 'Acknowledge' });
  await expect(message.locator('[data-ack-member="carol"]')).toContainText('waiting');

  await context.setOffline(true);
  await expect(strip(page)).toContainText('Not connected.', SOON);
  await ack.press('Enter');
  await ackMessage(yw.url, carol, Number((await message.getAttribute('id'))?.replace('m-', '')));
  await context.setOffline(false);
  await expect(message.locator('[data-ack-member="carol"]')).toHaveText(/carol acked \S+$/, SOON);
  await expect(ack).toBeFocused();
});

test('a conversation takes nothing from another one whose address the page has already', async ({ page, yw }) => {
  const start = (/** @type {string} */ subject) => startThread(yw.url, yw.adminToken, { subject, to: ['bob'], body: `About ${subject}.` });
  const [first, second] = [await start('the freeze'), await start('the release')];
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/inbox/${first}`);
  await page.locator('[data-region="list"] a[data-inspect]').filter({ hasText: 'the release' }).click();
  const messages = page.locator('[data-messages] > li');
  await expect(messages).toHaveText([/About the release\./]);

  /** @type {import('@playwright/test').Route[]} */
  const asked = [];
  await page.route(`**/ui/inbox/${first}*`, (route) => {
    asked.push(route);
    return asked.length === 1 ? undefined : route.continue();
  });
  await page.goBack();
  await expect.poll(() => asked.length).toBe(1);
  // The page puts a new list in place of this one in the same step in which it hands over the conversation it read.
  const list = await page.locator('[data-region="list"]').elementHandle();
  await postMessage(yw.url, yw.adminToken, second, 'It is out.');
  await expect.poll(() => list?.evaluate((region) => region.isConnected)).toBe(false);
  await expect(messages).toHaveText([/About the release\./, /It is out\./]);
  await asked[0]?.continue();
  await expect(messages).toHaveText([/About the freeze\./]);
});

test('a stream that the browser opens again by itself, and that brings nothing, is opened anew as well', async ({ page, yw }) => {
  await seedWidgets(yw);
  await signIn(page, yw.url, yw.memberToken);
  // The page behind the sign-in follows a stream of its own.
  await page.goto('about:blank');
  let opened = 0;
  await page.route('**/ui/events/stream*', (route) => {
    opened += 1;
    if (opened === 1) {
      return route.fulfill({ contentType: 'text/event-stream', body: 'retry: 50\nevent: alive\ndata: 1\n\n' });
    }
    return opened === 2 ? undefined : route.continue();
  });
  await page.clock.install();
  await page.goto(`${yw.url}/ui/kanban`);
  await expect(card(page, TITLES.review)).toBeVisible();
  await expect.poll(() => opened).toBe(2);
  await page.clock.fastForward(16_000);
  await expect.poll(() => opened).toBe(3);
  await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#4', title: 'Export orders' }]);
  await expect(card(page, 'Export orders')).toBeVisible();
  await expect(strip(page)).toBeEmpty(SOON);
});

test('a stream that is open and brings nothing for a while is opened anew, and the page says nothing of it', async ({ page, yw }) => {
  await seedWidgets(yw);
  let opened = 0;
  page.on('request', (request) => {
    opened += new URL(request.url()).pathname === '/ui/events/stream' ? 1 : 0;
  });
  await page.clock.install();
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/kanban`);
  await expect(card(page, TITLES.review)).toBeVisible();
  await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#4', title: 'Export orders' }]);
  await expect(card(page, 'Export orders'), 'the stream brings the work').toBeVisible();
  const before = opened;
  await page.clock.fastForward(16_000);
  await expect.poll(() => opened).toBe(before + 1);
  await page.clock.fastForward(4000);
  await expect(strip(page)).toBeEmpty();
});

test('a reply being written stays on the page when it is sent, or another conversation is opened, without the server', async ({ page, context, yw }) => {
  const { thread } = await seedWidgets(yw);
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/inbox/${thread}`);
  await markDocument(page);
  const field = page.getByRole('textbox', { name: 'Message' });
  await field.fill('Yes, go ahead.');

  await context.setOffline(true);
  await expect(strip(page)).toContainText('Not connected.', SOON);
  await page.getByRole('button', { name: 'Send' }).click();
  await expect(strip(page)).toContainText('Nothing was sent. Not connected.');
  await page.locator('[data-region="list"] a[data-inspect]').first().click();
  await expect(strip(page)).toContainText('That could not be shown. Not connected.');
  await expect(field).toHaveValue('Yes, go ahead.');
  await expectSameDocument(page);

  await context.setOffline(false);
  await expect(strip(page)).toBeEmpty(SOON);
  await expect(field).toHaveValue('Yes, go ahead.');
  await page.getByRole('button', { name: 'Send' }).click();
  await expect(page.locator('.msg--mine').filter({ hasText: 'Yes, go ahead.' })).toBeVisible();
});
