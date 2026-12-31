// @ts-check
/**
 * Alerts of the board, in a real browser against the real server, with the system's notifications and
 * the sound card played by the page: a person turns them on at the board, and a run of theirs that is
 * ready for review calls them in a hidden tab, with a sound when they asked for one and without the
 * title of its item. A sound the browser keeps back is told in words.
 */

import { expect, test } from './fixtures.js';
import { startRun } from './machine-api.js';
import { TITLES, seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';

const RUN = 'r-0123456789ab';

/** What the page showed and played. @typedef {{ alerts: string[], tones: number }} Told */

/** @param {import('@playwright/test').Page} page @returns {Promise<Told>} */
const told = (page) => page.evaluate(() => JSON.parse(document.documentElement.dataset.told ?? '{"alerts":[],"tones":0}'));

/** @param {import('@playwright/test').Page} page */
const playSystem = (page) => page.addInitScript(() => {
  const root = () => document.documentElement;
  const told = () => JSON.parse(root().dataset.told ?? '{"alerts":[],"tones":0}');
  class TestNotification {
    static permission = 'granted';
    /** @param {string} title @param {NotificationOptions} options */
    constructor(title, options) {
      const { alerts, tones } = told();
      root().dataset.told = JSON.stringify({ alerts: [...alerts, `${title} ${options.body}`], tones });
    }
    close() {}
  }
  class TestAudio extends AudioContext {
    get state() {
      return root().dataset.silent === undefined ? super.state : 'suspended';
    }
    createOscillator() {
      const { alerts, tones } = told();
      root().dataset.told = JSON.stringify({ alerts, tones: tones + 1 });
      return super.createOscillator();
    }
  }
  Object.defineProperty(window, 'Notification', { value: TestNotification });
  Object.defineProperty(window, 'AudioContext', { value: TestAudio });
});

/** @param {import('@playwright/test').Page} page @param {boolean} hidden */
const hide = (page, hidden) => page.evaluate((value) => {
  Object.defineProperty(document, 'hidden', { value, configurable: true });
  document.dispatchEvent(new Event('visibilitychange'));
}, hidden);

test("a run of one's own calls from a hidden tab when it is ready, with a sound once that was asked for", async ({ yw, page }) => {
  const { queued } = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, queued, 'alice-mac', RUN);
  await report({ state: 'implementing' });
  await playSystem(page);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban`);
  const card = page.getByRole('article').filter({ hasText: TITLES.queued });
  await expect(card).toContainText('Implementing');
  const alerts = page.getByRole('button', { name: 'Alerts', exact: true });
  const sound = page.getByRole('button', { name: 'Sound', exact: true });
  await expect(alerts).toHaveAttribute('aria-pressed', 'false');
  await expect(sound).toHaveCount(0);
  await alerts.click();
  await expect(alerts).toHaveAttribute('aria-pressed', 'true');
  await hide(page, true);
  await report({ state: 'waiting_for_person' });
  await expect(card).toContainText('Pull request to review');
  const silent = await told(page);
  expect(silent.alerts).toHaveLength(1);
  expect(silent.alerts.join()).not.toContain(TITLES.queued);
  expect(silent.tones).toBe(0);

  await hide(page, false);
  await sound.click();
  await expect(sound).toHaveAttribute('aria-pressed', 'true');
  await expect.poll(async () => (await told(page)).tones).toBeGreaterThan(0);
  const { tones } = await told(page);
  await hide(page, true);
  await report({ state: 'failed', reason: 'The fix rounds are spent' });
  await expect.poll(async () => (await told(page)).tones).toBeGreaterThan(tones);
  expect((await told(page)).alerts).toHaveLength(2);
});

test('the board says so when the browser keeps the sound back', async ({ yw, page }) => {
  await seedWidgets(yw);
  await playSystem(page);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban`);
  await page.getByRole('button', { name: 'Alerts', exact: true }).click();
  await page.evaluate(() => {
    document.documentElement.dataset.silent = 'yes';
  });
  await page.getByRole('button', { name: 'Sound', exact: true }).click();
  await expect(page.getByRole('status').filter({ hasText: 'no sound' })).toBeVisible();
});
