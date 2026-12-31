// @ts-check
/**
 * What a person can do by `/` while they write to the agent of a run: they narrow the actions, take one and
 * go on by the keyboard alone, and the words they wrote stay. A path at the beginning is sent as words. A new
 * session that was chosen before the run is sent back does not go with that, and the page says so.
 */

import { expect, test } from './fixtures.js';
import { windowOf } from './item-window.js';
import { hearAll, seeWords, sendSteps, startRun } from './machine-api.js';
import { CHECKOUT, MACHINE, keepsAsking } from './run-machine.js';
import { seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';

/** @typedef {import('@playwright/test').Page} Page */

const RUN = 'r-0123456789ab';

/** Agents that a machine can start with this model. @param {string} model */
const ready = (model) => ({ ready: { implementer: { program: 'Some Agent', model }, reviewer: { ready: { program: 'Other Agent' } } } });

/** A turn of the run. @param {number} number */
const ended = (number) => ({ number, session: 1, at: `2026-03-02T10:0${number}:00Z`, files: 'can' });

/** A run whose pull request waits for its person, and of which everything can be asked. */
const STANDING = {
  state: 'waiting_for_person',
  machine: MACHINE,
  sessions: {
    current: 1,
    list: [{ number: 1, program: 'Some Agent', model: 'large', began_at: '2026-03-02T09:05:00Z' }],
    takes: ['new_session', 'agents', 'review', 'back'],
    turns: [ended(1), ended(2), ended(3)],
  },
};

/** @param {string} words @param {number} turn */
const said = (words, turn) => ({ kind: 'said', text: { start: words }, turn });

/** @param {Page} page */
const actions = (page) => page.getByRole('listbox', { name: 'What you can do now' });

/**
 * Opens the run in the window of its item.
 * @param {Page} page
 * @param {import('./server-process.js').RunningServer} yw
 */
async function openRun(page, yw) {
  const { url, adminToken: token } = yw;
  const { queued } = await seedWidgets(yw);
  const silence = await keepsAsking(async () => {
    await hearAll(url, token, CHECKOUT, MACHINE, { agents: { usual: ready('large'), profiles: { fast: ready('small') } } });
  });
  const report = await startRun(url, token, queued, MACHINE.host, RUN);
  await report(STANDING);
  await sendSteps(url, token, RUN, 1, [said('Both are rounded once.', 1), said('I round up.', 2), said('And the label.', 3)]);
  await signIn(page, url, token);
  await page.goto(`${url}/ui/kanban/items/${queued}/runs/${RUN}`);
  const tell = page.getByRole('group', { name: 'Tell the agent' });
  return { queued, silence, tell, field: page.getByLabel('Tell the agent something') };
}

/** Types before all that stands in the field. @param {Page} page @param {import('@playwright/test').Locator} field @param {string} words */
async function typeFirst(page, field, words) {
  await field.evaluate((element) => {
    if (element instanceof HTMLTextAreaElement) {
      element.focus();
      element.setSelectionRange(0, 0);
    }
  });
  await page.keyboard.type(words);
}

test('who writes to an agent takes an action from the keyboard, and it opens what its button opens and leaves the words', async ({ page, yw }) => {
  const { silence, tell, field } = await openRun(page, yw);
  await field.fill('Round down.');
  await typeFirst(page, field, '/');
  await expect(actions(page).getByRole('option').locator('b')).toHaveText(['/new', '/agent', '/back', '/review']);
  await expect(field).toHaveRole('combobox');
  await page.keyboard.type('ag');
  await expect(actions(page).getByRole('option')).toHaveCount(1);
  await expect(actions(page).getByRole('option', { name: '/agent. Choose which agent goes on.' })).toBeVisible();
  await page.keyboard.press('Enter');
  await expect(actions(page)).toHaveCount(0);
  await expect(field).toHaveValue('Round down.');
  await expect(tell.getByRole('button', { name: 'Same agent, same session' })).toHaveAttribute('aria-expanded', 'true');
  await expect(tell.getByRole('group', { name: 'Which agent goes on' }).getByRole('radio', { name: 'The same agent' })).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(tell.getByRole('button', { name: 'Agents called fast, same session' })).toBeVisible();

  await typeFirst(page, field, '/n');
  await page.keyboard.press('Enter');
  await expect(tell.getByRole('checkbox', { name: 'In a new session' }), 'the choices that were open stay so').toBeFocused();

  await typeFirst(page, field, '/b');
  const places = page.getByRole('listbox', { name: 'Where to go back to' });
  await page.keyboard.down('Enter');
  await expect(places.getByRole('option').locator('small')).toHaveText(['I round up.', 'Both are rounded once.']);
  await page.keyboard.down('Enter');
  await page.keyboard.up('Enter');
  await expect(places, 'a key held too long takes nothing more').toBeVisible();
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Enter');
  const form = page.getByRole('dialog', { name: 'Go back in the run of widgets#3' });
  await expect(form.getByRole('textbox', { name: 'What to do instead' })).toBeFocused();
  await expect(form).toContainText('“Both are rounded once.”');
  await page.keyboard.press('Escape');
  await expect(form).toHaveCount(0);
  await expect(field, 'the focus is back where it was').toBeFocused();
  await expect(field).toHaveValue('Round down.');
  await silence();
});

test('a path at the beginning goes to the agent as words, and a comment has no actions', async ({ page, yw }) => {
  const { queued, silence, tell, field } = await openRun(page, yw);
  await expect(field).toBeVisible();
  await page.keyboard.press('ControlOrMeta+k');
  await page.keyboard.type('Show the keys');
  await page.keyboard.press('Enter');
  const keys = page.getByRole('dialog', { name: 'Keys' });
  await expect(keys.locator('dl > div').filter({ hasText: 'at the beginning of your words to an agent' }).locator('kbd')).toHaveText(['/']);
  await page.keyboard.press('Escape');
  await field.click();
  await page.keyboard.type('/');
  await expect(actions(page)).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(actions(page)).toHaveCount(0);
  await expect(windowOf(page, 'widgets#3'), 'the key put away the list alone').toBeVisible();
  await expect(field).toHaveValue('/');
  await page.keyboard.press('Backspace');
  await page.keyboard.type('/usr/bin is missing');
  await expect(actions(page)).toHaveCount(0);
  await page.keyboard.press('Enter');
  await page.keyboard.type('Add it.');
  await page.keyboard.press('ControlOrMeta+Enter');
  await expect(tell).toContainText('You said');
  expect((await seeWords(yw.url, yw.adminToken, RUN)).text).toBe('/usr/bin is missing\nAdd it.');

  await page.goto(`${yw.url}/ui/kanban/items/${queued}`);
  const comment = windowOf(page, 'widgets#3').getByLabel('Write a comment');
  await comment.click();
  await page.keyboard.type('/n');
  await expect(comment).toHaveValue('/n');
  await expect(page.getByRole('listbox')).toHaveCount(0);
  await silence();
});

test('a new session that was chosen and not sent is said to stay out of going back, and the words beside it go', async ({ page, yw }) => {
  const { silence, tell, field } = await openRun(page, yw);
  await field.fill('And the label.');
  await typeFirst(page, field, '/n');
  await page.keyboard.press('Enter');
  await expect(tell.getByRole('checkbox', { name: 'In a new session' })).toBeFocused();
  await page.keyboard.press('Space');
  await expect(tell.getByRole('button', { name: 'Same agent, new session' })).toBeVisible();

  await page.getByRole('button', { name: 'Go on from here…' }).first().click();
  const form = page.getByRole('dialog', { name: 'Go back in the run of widgets#3' });
  await form.getByRole('textbox', { name: 'What to do instead' }).fill('Round down.');
  await form.getByRole('button', { name: 'Go back' }).click();
  await expect(tell).toContainText('A new session or other agents cannot be asked for together with going back.');

  await tell.getByRole('button', { name: 'Change it' }).click();
  await expect(tell).toContainText('A new session or other agents do not go with going back, so that is left out.');
  await expect(field).toHaveValue('Round down.\n\nAnd the label.');
  await tell.getByRole('button', { name: 'Save' }).click();
  await expect(tell).toContainText('You asked to go back');
  await expect(tell).toContainText('And the label.');
  const { text, wish } = await seeWords(yw.url, yw.adminToken, RUN);
  expect({ text, wish }).toEqual({ text: 'Round down.\n\nAnd the label.', wish: { back: { turn: 1, files: false } } });
  await silence();
});
