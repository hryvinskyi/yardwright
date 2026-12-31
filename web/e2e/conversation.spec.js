// @ts-check
/**
 * Conversations on the Inbox in a real browser: a reply posts through the form and a teammate's
 * message appears live, the conversation keeping itself current without the page's change notice
 * and over the page's one event stream; a message posted while a conversation opens in place shows
 * once it is open; opening an unread conversation counts it read on the rail and in the list
 * without a reload; on the page answering a refused reply, a message that arrives live takes its
 * rendered form without a GET of the address the reply was posted to; a message has its marks drawn
 * when the page opens, when the conversation opens in place and when it arrives live, and is never
 * wider than its panel; a reference in one that arrives live becomes a link without a reload while a
 * half-written reply stays in the form;
 * without scripts what was typed reads as typed; a recipient acknowledges an urgent
 * message, and one that arrives live; the author sees an acknowledgement arrive; an escalation
 * reads as from yw and leaves Now's Arbitrate card once acknowledged; a token the server does not
 * know is refused at sign-in; and the policy watch fails a page that breaks the policy.
 */

import {
  ackMessage,
  applySettings,
  describeItem,
  escalateItem,
  importItems,
  postMessage,
  startThread,
  widgetsSettings,
  writeNote,
} from './yw-api.js';
import { watchPolicy } from './csp-watch.js';
import { expect, test } from './fixtures.js';
import { holdBack } from './hold-back.js';
import { expectSameDocument, markDocument } from './same-document.js';
import { signIn } from './sign-in.js';

/** The path of the page's event stream. */
const STREAM_PATH = '/ui/events/stream';

/**
 * Counts the requests to the event stream of the document shown that have neither finished nor
 * failed. A request that loads another document into the page starts the count again, since the
 * browser does not always report the end of the stream of a document it left.
 * @param {import('@playwright/test').Page} page
 * @returns {() => number} how many are open now
 */
function watchStreams(page) {
  /** @type {Set<import('@playwright/test').Request>} */
  const open = new Set();
  page.on('request', (request) => {
    if (request.isNavigationRequest() && request.frame() === page.mainFrame()) {
      open.clear();
    } else if (new URL(request.url()).pathname === STREAM_PATH) {
      open.add(request);
    }
  });
  page.on('requestfinished', (request) => open.delete(request));
  page.on('requestfailed', (request) => open.delete(request));
  return () => open.size;
}

/**
 * The messages of the conversation shown.
 * @param {import('@playwright/test').Page} page
 * @returns {import('@playwright/test').Locator}
 */
function messages(page) {
  return page.getByRole('list', { name: 'Messages, oldest first' });
}

/**
 * The page's notice that something changed.
 * @param {import('@playwright/test').Page} page
 * @returns {import('@playwright/test').Locator}
 */
function changed(page) {
  return page.getByRole('status').filter({ hasText: 'Something changed' });
}

test('a reply posts, and a message posted meanwhile appears live over the one event stream', async ({
  page,
  yw,
}) => {
  const openStreams = watchStreams(page);
  const threadId = await startThread(yw.url, yw.adminToken, {
    subject: 'Rounding rules',
    to: ['bob'],
    body: '- May I touch `round.rs`?',
  });

  await signIn(page, yw.url, yw.memberToken);
  await page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: /^Inbox/ }).click();
  await page.waitForURL(`${yw.url}/ui/inbox`, { waitUntil: 'load' });
  await markDocument(page);
  await page.locator('[data-region="list"]').getByRole('link', { name: 'Rounding rules' }).click();
  await expect(page).toHaveURL(`${yw.url}/ui/inbox/${threadId}`);
  await expect(page.locator('[data-inspector-heading]')).toHaveText('Rounding rules');
  await expect(messages(page).locator('.msg__body li')).toHaveText('May I touch round.rs?');
  await expectSameDocument(page);

  await page.getByRole('textbox', { name: 'Message' }).fill('Yes, go ahead.');
  await page.getByRole('button', { name: 'Send' }).click();
  await page.waitForURL(new RegExp(`/ui/inbox/${threadId}#m-\\d+$`), { waitUntil: 'load' });
  await expect(messages(page).getByText('Yes, go ahead.')).toBeVisible();
  await expect(messages(page).locator('.msg--mine')).toHaveCount(1);

  await markDocument(page);
  await postMessage(yw.url, yw.adminToken, threadId, 'Thanks, shipping it today.');
  await expect(messages(page).getByText('Thanks, shipping it today.')).toBeVisible();
  await expect(page.locator('[data-live-pill]')).toBeVisible();
  await expect(changed(page)).toBeHidden();
  await expect.poll(openStreams).toBe(1);
  await expectSameDocument(page);
});

test('a message posted while a conversation opens in place shows once it is open, and only once', async ({
  page,
  yw,
}) => {
  const threadId = await startThread(yw.url, yw.adminToken, {
    subject: 'Rounding rules',
    to: ['bob'],
    body: 'May I touch round.rs?',
  });

  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/inbox`);
  await markDocument(page);
  const address = `${yw.url}/ui/inbox/${threadId}`;
  // The server renders the conversation before the message is posted, and its answer reaches the
  // page only after the page's stream has delivered the message to the screen. The page then asks for
  // the conversation again, and that answer is the server's own.
  await page.route(
    address,
    async (route) => {
      const rendered = await route.fetch();
      const screenSawIt = page.waitForRequest((request) => new URL(request.url()).pathname === '/ui/inbox');
      await postMessage(yw.url, yw.adminToken, threadId, 'Posted while it opened.');
      await screenSawIt;
      await route.fulfill({ response: rendered });
    },
    { times: 1 },
  );

  await page.locator('[data-region="list"]').getByRole('link', { name: 'Rounding rules' }).click();
  await expect(page).toHaveURL(address);
  await expect(messages(page).getByText('May I touch round.rs?')).toBeVisible();
  await expect(messages(page).getByText('Posted while it opened.')).toBeVisible();
  await expect(messages(page).getByText('Posted while it opened.')).toHaveCount(1);
  await expectSameDocument(page);
});

test('opening an unread conversation in place counts it read on the rail and in the list at once', async ({
  page,
  yw,
}) => {
  await startThread(yw.url, yw.adminToken, {
    subject: 'Rounding rules',
    to: ['bob'],
    body: 'May I touch round.rs?',
  });

  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/inbox`);
  const inboxCount = page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: /^Inbox/ }).locator('.k');
  const peopleCount = page.getByRole('navigation', { name: 'Conversations' }).getByRole('link', { name: /^People/ });
  const row = page.locator('[data-region="list"] [data-row]').filter({ hasText: 'Rounding rules' });
  await expect(inboxCount).toHaveText('1');
  await expect(peopleCount.locator('.k')).toHaveText('1');
  await expect(row.locator('.s--review')).toHaveCount(1);
  await markDocument(page);

  await row.getByRole('link', { name: 'Rounding rules' }).click();
  await expect(page.locator('[data-inspector-heading]')).toHaveText('Rounding rules');
  await expect(inboxCount).toHaveText('0');
  await expect(peopleCount.locator('.k')).toHaveText('0');
  await expect(row.locator('.s--review')).toHaveCount(0);
  await expect(row).toHaveAttribute('aria-current', 'true');
  await expect(page.locator('[data-inspector-heading]')).toBeFocused();
  await expectSameDocument(page);
});

/** The longest reply the service takes, in bytes. */
const LONGEST_REPLY = 16_384;

test('a message arriving on the page of a refused reply is rendered without a GET of the address posted to', async ({
  page,
  yw,
}) => {
  const threadId = await startThread(yw.url, yw.adminToken, {
    subject: 'Rounding rules',
    to: ['bob'],
    body: 'Which ticket holds the rounding?',
  });
  const postedTo = `/ui/threads/${threadId}/messages`;
  /** @type {string[]} */
  const fetchedWithGet = [];
  page.on('request', (request) => {
    if (request.method() === 'GET' && new URL(request.url()).pathname === postedTo) {
      fetchedWithGet.push(request.url());
    }
  });

  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/inbox/${threadId}`);
  const reply = page.getByRole('textbox', { name: 'Message' });
  await reply.fill('x'.repeat(LONGEST_REPLY + 1));
  const sent = page.waitForResponse((response) => new URL(response.url()).pathname === postedTo);
  await page.getByRole('button', { name: 'Send' }).click();
  expect((await sent).status()).toBe(422);
  await expect(page).toHaveURL(`${yw.url}${postedTo}`);
  await markDocument(page);

  const rendered = page.waitForResponse(
    (response) => response.request().method() === 'GET' && new URL(response.url()).pathname === `/ui/inbox/${threadId}`,
  );
  const messageId = await postMessage(yw.url, yw.adminToken, threadId, 'It is gh:acme/widgets#7, see there.');
  const live = page.locator(`#m-${messageId}`);
  await expect(live.locator('.msg__body')).toHaveText('It is gh:acme/widgets#7, see there.');
  expect((await rendered).status()).toBe(200);
  await expect(live.getByRole('link', { name: 'gh:acme/widgets#7' })).toHaveAttribute(
    'href',
    'https://github.com/acme/widgets/issues/7',
  );
  expect(fetchedWithGet).toEqual([]);
  await expect(reply).toHaveValue('x'.repeat(LONGEST_REPLY + 1));
  await expectSameDocument(page);
});

test('Escape on a tick of the reply keeps the conversation open and what was typed', async ({ page, yw }) => {
  const thread = await startThread(yw.url, yw.adminToken, { subject: 'Rounding rules', to: ['bob'], body: 'Half up?' });
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/inbox/${thread}`);
  const reply = page.getByRole('textbox', { name: 'Message' });
  await reply.fill('Half even.');
  await page.getByRole('checkbox', { name: /acknowledge/ }).check();
  await markDocument(page);
  await page.keyboard.press('Escape');
  await postMessage(yw.url, yw.adminToken, thread, 'Or half down?');
  await expect(messages(page).getByText('Or half down?')).toBeVisible();
  await expect(reply).toHaveValue('Half even.');
  await page.locator('[data-inspector-heading]').focus();
  await page.keyboard.press('Escape');
  await expect(reply).toHaveCount(0);
  await expectSameDocument(page);
});

test('a message is shown with its marks drawn, and one that arrives live too, before and after its reference is a link', async ({
  page,
  yw,
}) => {
  const code = `round(total); // ${'x'.repeat(300)}`;
  const threadId = await startThread(yw.url, yw.adminToken, {
    subject: 'Rounding rules',
    to: ['bob'],
    body: `Which ticket **holds** it?\n- \`round.rs\`\n\n\`\`\`\n${code}\n\`\`\`\nSee [the rules](https://example.com/a).`,
  });

  await signIn(page, yw.url, yw.memberToken);
  const address = `${yw.url}/ui/inbox/${threadId}`;
  await page.goto(address);
  const opened = messages(page).locator('.msg__body');
  await expect(opened).toHaveText(`Which ticket holds it?round.rs${code}See the rules.`);
  await expect(opened.locator('li code')).toHaveText('round.rs');
  await expect(opened.getByRole('group', { name: 'Code' })).toHaveText(code);
  const rules = opened.getByRole('link', { name: 'the rules' });
  await expect(rules).toHaveAttribute('target', '_blank');
  await expect(rules).toHaveAttribute('rel', /\bnoopener\b/);
  await expect(rules).toHaveCSS('text-decoration-line', 'underline');
  for (const width of [390, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    const over = await page.locator('[data-region="inspector"]').evaluate((panel) => panel.scrollWidth - panel.clientWidth);
    expect(over, `at ${width} nothing is wider than the panel`).toBeLessThanOrEqual(0);
  }

  const reply = page.getByRole('textbox', { name: 'Message' });
  await reply.fill('Half a sent');
  await markDocument(page);
  const showRendered = await holdBack(page, address);
  const messageId = await postMessage(yw.url, yw.adminToken, threadId, 'It is:\n- gh:acme/widgets#7, see `there`');
  const live = page.locator(`#m-${messageId}`).locator('.msg__body');
  await expect(live).toHaveText('It is:gh:acme/widgets#7, see there');
  await expect(live.getByRole('link')).toHaveCount(0);
  showRendered();
  await expect(live.locator('li').getByRole('link', { name: 'gh:acme/widgets#7' })).toHaveAttribute(
    'href',
    'https://github.com/acme/widgets/issues/7',
  );
  await expect(live).toHaveText('It is:gh:acme/widgets#7, see there');
  await expect(reply).toHaveValue('Half a sent');
  await expect(changed(page)).toBeHidden();
  await expectSameDocument(page);
});

test('without scripts a message, a description and a note read as typed, line by line', async ({ browser, yw }) => {
  const typed = 'Round **once**:\n- the total\n- each `line`';
  const [itemId] = await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#5', title: 'Shared rates' }]);
  if (itemId === undefined) {
    throw new Error('the import created no item');
  }
  await describeItem(yw.url, yw.adminToken, itemId, typed);
  await writeNote(yw.url, yw.adminToken, itemId, typed);
  const threadId = await startThread(yw.url, yw.adminToken, { subject: 'Rounding rules', to: ['bob'], body: typed });

  const page = await browser.newPage({ javaScriptEnabled: false });
  try {
    await signIn(page, yw.url, yw.memberToken);
    await page.goto(`${yw.url}/ui/inbox/${threadId}`);
    expect(await messages(page).locator('.msg__body').innerText()).toBe(typed);
    await page.goto(`${yw.url}/ui/items/${itemId}`);
    for (const name of ['Notes', 'Description']) {
      const section = page.locator('.blk').filter({ has: page.getByRole('heading', { name }) });
      expect(await section.innerText()).toContain(typed);
    }
  } finally {
    await page.close();
  }
});

test('a recipient acknowledges an urgent message, and one that arrives live', async ({ page, yw }) => {
  const threadId = await startThread(yw.url, yw.adminToken, {
    subject: 'Staging is down',
    to: ['bob'],
    body: 'Do not deploy until I say so.',
    importance: 'urgent',
    ack_required: true,
  });

  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/inbox`);
  const row = page.locator('[data-region="list"] [data-row]').filter({ hasText: 'Staging is down' });
  await expect(row.getByText('urgent', { exact: true })).toBeVisible();
  await row.getByRole('link', { name: 'Staging is down' }).click();
  await expect(page).toHaveURL(`${yw.url}/ui/inbox/${threadId}`);
  const inspector = page.locator('[data-region="inspector"]');
  await expect(inspector.locator('.insp__top').getByText('urgent', { exact: true })).toBeVisible();

  const acks = inspector.getByRole('list', { name: 'Acknowledgements' });
  await expect(acks.locator('[data-ack-member="bob"]')).toHaveText(/bob \(you\) waiting$/);
  await inspector.getByRole('button', { name: 'Acknowledge' }).click();
  await page.waitForURL(new RegExp(`/ui/inbox/${threadId}#m-\\d+$`), { waitUntil: 'load' });
  await expect(acks.locator('[data-ack-member="bob"]')).toHaveText(/bob \(you\) acked \S+$/);
  await expect(inspector.getByRole('button', { name: 'Acknowledge' })).toHaveCount(0);

  const liveId = await postMessage(yw.url, yw.adminToken, threadId, 'Still down; confirm you are holding.', {
    importance: 'high',
    ack_required: true,
  });
  const live = page.locator(`#m-${liveId}`);
  await expect(live.getByText('high', { exact: true })).toBeVisible();
  await live.getByRole('button', { name: 'Acknowledge' }).click();
  await expect(page).toHaveURL(new RegExp(`/ui/inbox/${threadId}#m-${liveId}$`));
  await expect(page.locator(`#m-${liveId} [data-ack-member="bob"]`)).toHaveText(/bob \(you\) acked \S+$/);
});

test("the author sees a recipient's acknowledgement arrive without a reload", async ({ page, yw }) => {
  const threadId = await startThread(yw.url, yw.adminToken, {
    subject: 'Freeze the release branch',
    to: ['bob'],
    body: 'Cutting the release at noon.',
  });
  const messageId = await postMessage(yw.url, yw.adminToken, threadId, 'No merges until I say so.', {
    ack_required: true,
  });

  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/inbox/${threadId}`);
  const asked = page.locator(`#m-${messageId}`);
  const bob = asked.getByRole('list', { name: 'Acknowledgements' }).locator('[data-ack-member="bob"]');
  await expect(bob).toHaveText(/bob waiting$/);
  await expect(asked.getByRole('button', { name: 'Acknowledge' })).toHaveCount(0);
  await markDocument(page);

  await ackMessage(yw.url, yw.memberToken, messageId);
  await expect(bob).toHaveText(/^✓ bob acked \S+$/);
  await expect(bob.locator('time')).toHaveAttribute('datetime', /^\d{4}-\d{2}-\d{2}T/);
  await expectSameDocument(page);
});

test("an escalation reads from yw and leaves Now's Arbitrate card once the arbiter acknowledges it", async ({
  page,
  yw,
}) => {
  await applySettings(yw.url, yw.adminToken, widgetsSettings());
  const [itemId] = await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#5', title: 'Shared rates' }]);
  if (itemId === undefined) {
    throw new Error('the import created no item');
  }
  const { threadId, messageId } = await escalateItem(
    yw.url,
    yw.adminToken,
    itemId,
    'Two agents keep undoing each other in the rate table.',
  );

  await signIn(page, yw.url, yw.memberToken);
  const card = page.locator('article.need').filter({ hasText: 'Arbitrate' });
  await expect(card).toBeVisible();
  await card.locator(`a[href="/ui/inbox/${threadId}"]`).first().click();
  await expect(page).toHaveURL(`${yw.url}/ui/inbox/${threadId}`);

  const notice = page.locator(`#m-${messageId}`);
  await expect(notice).toHaveClass(/\bmsg--system\b/);
  await expect(notice.locator('.msg__head')).toContainText('from yw');
  await expect(notice.locator('.msg__head .mono')).toHaveCount(0);
  await expect(notice.locator('.msg__body')).toContainText('alice asks the arbiters of this project (bob)');
  await expect(notice.getByText('urgent', { exact: true })).toBeVisible();
  await notice.getByRole('button', { name: 'Acknowledge' }).click();
  await expect(page.locator(`#m-${messageId} [data-ack-member="bob"]`)).toHaveText(/bob \(you\) acked \S+$/);

  await page.goto(`${yw.url}/ui/`);
  await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
  await expect(card).toHaveCount(0);
});

test('a token the server does not know is refused on the login page', async ({ page, yw }) => {
  await page.goto(`${yw.url}/ui/login`);
  await page.getByLabel('Paste your token').fill('yw_not-a-token-of-this-server-0123456789');
  await page.getByRole('button', { name: 'Sign in' }).click();
  await expect(page.getByRole('alert')).toContainText("That token wasn't recognised");
  await expect(page).toHaveURL(`${yw.url}/ui/login`);
});

test('the policy watch sees a script the policy forbids', async ({ browser, yw }) => {
  const page = await browser.newPage();
  try {
    const policy = await watchPolicy(page);
    await page.goto(`${yw.url}/ui/login`);
    await page.evaluate(() => {
      const script = document.createElement('script');
      script.textContent = 'document.title = "ran"';
      document.head.append(script);
    });
    await expect.poll(() => policy.violations().length).toBeGreaterThan(0);
    expect(await page.title()).not.toBe('ran');
  } finally {
    await page.close();
  }
});

test('a conversation opened in place after a resync with no event since opens without reloading the page', async ({
  page,
  yw,
}) => {
  await startThread(yw.url, yw.adminToken, {
    subject: 'Rounding rules',
    to: ['bob'],
    body: 'May I touch round.rs?',
  });

  await signIn(page, yw.url, yw.memberToken);
  let streams = 0;
  page.on('request', (request) => {
    if (new URL(request.url()).pathname === '/ui/events/stream') {
      streams += 1;
    }
  });
  // The page's stream is refused once, and the session check then says that the log no longer
  // reaches back to the page's cursor, as it does once the retention removed those events; the
  // stream resumes from the newest event, and nothing happens in the project after that.
  await page.route((url) => url.pathname === '/ui/events/stream', (route) => route.fulfill({ status: 410 }), {
    times: 1,
  });
  await page.route(
    (url) => url.pathname === '/ui/session',
    async (route) => {
      const after = Number(new URL(route.request().url()).searchParams.get('after') ?? '0');
      await route.fulfill({
        status: 410,
        contentType: 'application/json',
        body: JSON.stringify({
          error: { code: 'cursor_expired', message: 'The events are gone.', details: { latest: after } },
        }),
      });
    },
    { times: 1 },
  );
  await page.goto(`${yw.url}/ui/inbox`);
  await expect.poll(() => streams).toBeGreaterThanOrEqual(2);
  await markDocument(page);

  const row = page.locator('[data-region="list"] [data-row]').filter({ hasText: 'Rounding rules' });
  await row.getByRole('link', { name: 'Rounding rules' }).click();
  await expect(page.locator('[data-inspector-heading]')).toHaveText('Rounding rules');
  // Longer than a reload would take to replace the document.
  await page.waitForTimeout(1000);
  await expectSameDocument(page);
  await expect(page.locator('[data-inspector-heading]')).toHaveText('Rounding rules');
});
