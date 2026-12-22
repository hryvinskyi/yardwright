// @ts-check

import { DatabaseSync } from 'node:sqlite';
import { startServer } from './server-process.js';
import { expect, serverBinary, test } from './fixtures.js';
import { seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';

/**
 * @param {import('./server-process.js').RunningServer} yw
 * @param {number} item
 * @param {string} run
 * @param {string} text
 */
async function ask(yw, item, run, text) {
  const turn = 1;
  for (const [path, body] of [
    ['notes', { text, run_note: { run, turn, kind: 'question' } }],
    ['run-question-hold', { run, turn }],
  ]) {
    const response = await fetch(`${yw.url}/v1/items/${item}/${path}`, {
      method: 'POST',
      headers: { authorization: `Bearer ${yw.adminToken}`, 'content-type': 'application/json' },
      body: JSON.stringify(body),
    });
    expect(response.status).toBe(201);
  }
}

test('live questions preserve a draft and only the answered turn leaves the badge', async ({ yw, page }) => {
  const { queued, working } = await seedWidgets(yw);
  await signIn(page, yw.url, yw.adminToken);
  const link = page.locator('[data-questions-link]');
  await link.click();
  await expect(page.getByText(/No questions are waiting/)).toBeVisible();
  await expect(page.getByText(/Telegram and email alerts are unavailable/)).toBeVisible();
  await ask(yw, queued, 'r-first', 'Which <rate> applies?');
  const draft = page.getByLabel('Your answer');
  await expect(page.getByText('Which <rate> applies?')).toBeVisible();
  const reply = 'Use the published rate.\nRound up.';
  await draft.fill(reply);
  await ask(yw, working, 'r-other', 'Which currency?');
  await expect(link.locator('.k')).toHaveText('2');
  await expect(draft).toHaveValue(reply);
  await page.getByRole('button', { name: 'Send answer' }).click();
  await expect(page.getByText('Answer saved', { exact: true })).toBeVisible();
  await expect(page.getByText(reply)).toBeVisible();
  await expect(page.getByText('Which currency?')).toBeVisible();
  await expect(link.locator('.k')).toHaveText('1');
  const response = await fetch(`${yw.url}/v1/run-questions`, {
    headers: { authorization: `Bearer ${yw.adminToken}` },
  });
  expect(await response.json()).toMatchObject({
    questions: expect.arrayContaining([
      expect.objectContaining({ run: 'r-first', answer: reply }),
      expect.objectContaining({ run: 'r-other', answer: null }),
    ]),
  });
});

test('the questions page rejects expired forms and keeps the answer open', async ({ yw, page }) => {
  const { queued } = await seedWidgets(yw);
  await ask(yw, queued, 'r-first', 'Which rate?');
  await signIn(page, yw.url, yw.adminToken);
  const url = `${yw.url}/ui/questions/${queued}/r-first/1/answer`;
  const response = await page.request.post(url, { form: { answer: 'Twenty percent' } });
  expect(response.status()).toBe(403);
  await page.goto(`${yw.url}/ui/questions#turn-${queued}-r-first-1`);
  await expect(page.locator('h2:target')).toContainText('r-first');
  await expect(page.getByLabel('Your answer')).toBeVisible();
});

test('browser alerts follow new questions on another screen after opting in', async ({ yw, page }) => {
  const { queued } = await seedWidgets(yw);
  await page.addInitScript(() => {
    class TestNotification {
      static permission = 'granted';
      constructor() {
        document.body.dataset.alertShown = 'yes';
      }
      close() {}
    }
    Object.defineProperty(window, 'Notification', { value: TestNotification });
  });
  await signIn(page, yw.url, yw.adminToken);
  await page.locator('[data-questions-link]').click();
  await page.locator('[data-question-notifications]').click();
  await expect(page.locator('[data-question-notification-status]')).toContainText('Alerts are on');
  await page.goto(`${yw.url}/ui/claims`);
  await page.evaluate(() => {
    Object.defineProperty(document, 'hidden', { value: true });
    document.dispatchEvent(new Event('visibilitychange'));
  });
  await ask(yw, queued, 'r-question', 'Which service?');
  await expect(page.locator('body')).toHaveAttribute('data-alert-shown', 'yes');
  await page.locator('[data-questions-link]').click();
  await expect(page.getByText('Which service?')).toBeVisible();
});

test('a phone keyboard can open a question and send its answer without horizontal scrolling', async ({ yw, page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const { queued } = await seedWidgets(yw);
  await ask(yw, queued, 'r-long', 'How should I handle ' + 'a'.repeat(120) + '?');
  await signIn(page, yw.url, yw.adminToken);
  const link = page.locator('[data-questions-link]');
  await link.focus();
  await page.keyboard.press('Enter');
  const field = page.getByLabel('Your answer');
  await expect(field).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await field.focus();
  await page.keyboard.type('Keep the original.');
  await page.keyboard.press('Tab');
  await expect(page.getByRole('button', { name: 'Send answer' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.getByText('Keep the original.')).toBeVisible();
  await expect(link.locator('.k')).toHaveText('0');
});

test('alerts require confirmed channels and each choice persists separately', async ({ page }) => {
  const yw = await startServer(serverBinary(), true);
  try {
    await signIn(page, yw.url, yw.adminToken);
    await page.goto(`${yw.url}/ui/questions`);
    const telegram = page.getByRole('checkbox', { name: 'Telegram' });
    const email = page.getByRole('checkbox', { name: 'Email' });
    await expect(email).toBeDisabled();
    await expect(page.getByText('yw notify email you@example.com')).toBeVisible();
    await expect(page.getByText(/up to 500 characters/)).toBeVisible();

    // Simulate a confirmed email and an existing opt-in after Telegram became unavailable.
    const db = new DatabaseSync(yw.database, { timeout: 5000 });
    try {
      const insert = db.prepare(`INSERT INTO notify_channels
        (project_id, member_id, kind, state, address, at, created_at)
        SELECT project_id, id, ?, 'confirmed', ?, created_at, created_at FROM members WHERE handle = 'alice'`);
      insert.run('telegram', '123456');
      insert.run('email', 'alice@example.com');
      db.exec(`INSERT INTO run_question_opt_ins (project_id, member_id, kind)
        SELECT project_id, member_id, kind FROM notify_channels WHERE kind = 'telegram'`);
    } finally {
      db.close();
    }
    await page.reload();
    await expect(telegram).toBeChecked();
    await expect(email).toBeEnabled();
    await expect(email).not.toBeChecked();
    const expired = await page.request.post(`${yw.url}/ui/questions/alerts/email`, { form: { enabled: 'true' } });
    expect(expired.status()).toBe(403);
    await email.check();
    await page.getByRole('button', { name: 'Save email alerts' }).click();
    await expect(telegram).toBeChecked();
    await telegram.uncheck();
    await page.getByRole('button', { name: 'Save telegram alerts' }).click();
    await page.reload();
    await expect(telegram).toHaveCount(0);
    await expect(email).toBeChecked();
  } finally {
    await yw.stop();
  }
});
