// @ts-check

import { DatabaseSync } from 'node:sqlite';
import { expect, serverBinary, test } from './fixtures.js';
import { askFromRun } from './machine-api.js';
import { TITLES, seedWidgets } from './seed.js';
import { SENDS_MAIL, startServer } from './server-process.js';
import { signIn } from './sign-in.js';

/**
 * @param {import('./server-process.js').RunningServer} yw
 * @param {number} item
 * @param {string} run
 * @param {string} text
 */
const ask = (yw, item, run, text) => askFromRun(yw.url, yw.adminToken, item, run, text);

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
  await expect(page.getByRole('heading', { name: `widgets#3 ${TITLES.queued}` })).toBeVisible();
  await expect(page.getByRole('heading', { name: `widgets#1 ${TITLES.working}` })).toBeVisible();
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

test('what an agent offers to choose from is answered by a choice, and what it leaves open in words', async ({ yw, page }) => {
  const { queued } = await seedWidgets(yw);
  const asked = '1. Which <rate> applies?\n   a) The published one\n   b) None\n2. Which currency?';
  await ask(yw, queued, 'r-first', `Run r-first asks:\n${asked}\n\nAnswer with: yw run answer r-first "<your answer>"\n\nQuestion turn 1.`);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/questions`);
  const send = page.getByRole('button', { name: 'Send answer' });
  const rate = page.getByRole('group', { name: '1. Which <rate> applies?' });
  const words = page.getByLabel('In your own words');
  await rate.getByRole('radio', { name: 'None' }).check();
  await words.fill(' ');
  await send.click();
  await expect(words).toBeFocused();
  await expect(rate.getByRole('radio', { name: 'None' })).toBeChecked();
  await words.evaluate((field) => field instanceof HTMLTextAreaElement && field.form?.submit());
  await expect(page.getByText(/each question needs one of the answers it offers, or words of your own/i)).toBeVisible();

  await page.goto(`${yw.url}/ui/questions`);
  await rate.getByRole('radio', { name: 'None' }).check();
  await words.fill('Euro.');
  await send.click();
  await expect(page.getByText('Answer saved', { exact: true })).toBeVisible();
  await expect(page.locator('.question__reply .question__text')).toHaveText('1. None\n\nEuro.', { useInnerText: true });
});

test('what an agent asks is shown with its marks drawn and its number, and the answers as they are typed', async ({ yw, page }) => {
  const { queued, working } = await seedWidgets(yw);
  const asked = '1. Which **rate** applies?\n   a) The **published** one\n2. Which `currency` does each row have, and what is written in a row that has none of its own because it was made before there were any?';
  await ask(yw, queued, 'r-first', `Run r-first asks:\n${asked}\n\nAnswer with: yw run answer r-first "<your answer>"\n\nQuestion turn 1.`);
  await ask(yw, working, 'r-other', 'Is `round()` **exact**? See https://example.com/a*b*c.');
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/questions`);
  const first = page.locator('.question').filter({ hasText: 'r-first' });
  const other = page.locator('.question').filter({ hasText: 'r-other' });
  await expect(other.locator('strong')).toHaveText('exact');
  await expect(other.locator('code')).toHaveText('round()');
  await expect(other.getByRole('link', { name: 'https://example.com/a*b*c', exact: true })).toHaveAttribute('href', 'https://example.com/a*b*c');

  await expect(first.getByRole('group', { name: '1. Which rate applies?' }).locator('strong')).toHaveText('rate');
  const second = first.locator('.question__asked');
  await expect(second).toHaveText(/^2\.\s+Which currency does each row have/, { useInnerText: true });
  const number = second.getByText('2.', { exact: true });
  expect(await number.evaluate((element) => {
    const words = document.createRange();
    words.selectNodeContents(element);
    return words.getClientRects().length;
  }), 'the number keeps its point beside it').toBe(1);
  await expect(first.locator('code')).toHaveText('currency');
  await expect(first.locator('ol')).toHaveCount(0);
  await first.getByRole('radio', { name: 'The **published** one' }).check();
  await first.getByLabel('In your own words').fill('In `EUR`.');
  await first.getByRole('button', { name: 'Send answer' }).click();
  await expect(first.locator('.question__reply .question__text')).toHaveText('1. The **published** one\n\nIn `EUR`.', { useInnerText: true });
});

test('own words chosen and not written are asked for with the choices kept, and another choice does without them', async ({ yw, page }) => {
  const { queued } = await seedWidgets(yw);
  const asked = '1. Which rate?\n   a) The published one\n2. Which currency?\n   a) Euro';
  await ask(yw, queued, 'r-first', `Run r-first asks:\n${asked}\n\nAnswer with: yw run answer r-first "<your answer>"\n\nQuestion turn 1.`);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/questions`);
  const send = page.getByRole('button', { name: 'Send answer' });
  const currency = page.getByRole('group', { name: '2. Which currency?' });
  await page.getByRole('radio', { name: 'The published one' }).check();
  await currency.getByRole('radio', { name: 'In my own words, below' }).check();
  await send.click();
  await expect(page.getByLabel('In your own words')).toBeFocused();
  await expect(page.getByRole('radio', { name: 'The published one' })).toBeChecked();
  await currency.getByRole('radio', { name: 'Euro' }).check();
  await send.click();
  await expect(page.locator('.question__reply .question__text')).toHaveText('1. The published one\n2. Euro', { useInnerText: true });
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
  const yw = await startServer(serverBinary(), SENDS_MAIL);
  try {
    await signIn(page, yw.url, yw.adminToken);
    await page.goto(`${yw.url}/ui/questions`);
    const telegram = page.getByRole('checkbox', { name: 'Telegram' });
    const email = page.getByRole('checkbox', { name: 'Email' });
    await expect(email).toBeDisabled();
    await expect(page.getByRole('link', { name: 'Confirm your mail address in Settings' })).toHaveAttribute('href', '/ui/settings#settings-mail');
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
    // The page that comes after a save has the tick in its markup; one that was only clicked has not.
    await expect(email).toHaveAttribute('checked');
    await expect(telegram).toBeChecked();
    await telegram.uncheck();
    await page.getByRole('button', { name: 'Save telegram alerts' }).click();
    await expect(telegram).toHaveCount(0);
    await expect(email).toBeChecked();
    await page.reload();
    await expect(email).toBeChecked();
    await expect(telegram).toHaveCount(0);
  } finally {
    await yw.stop();
  }
});
