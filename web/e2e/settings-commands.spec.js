// @ts-check
/**
 * Changing the commands that the runs of a machine execute, in a real browser against the real server; the
 * machine is played by the calls it makes, with the seal of its code. A machine that takes no commands from
 * the browser says how it would. Only its code opens the commands, and the code leaves the page in no
 * request and is kept in no storage. A change nobody answered is looked after, and one that was answered
 * without the seal is not told as unsaved. On a phone a long command wraps, and rows are put in order from
 * the keyboard.
 */

import { expect, test } from './fixtures.js';
import { CODE, named, stands, takesCommands } from './sealed-machine.js';
import { signIn } from './sign-in.js';

/** @typedef {import('@playwright/test').Page} Page */
/** @typedef {import('@playwright/test').Locator} Locator */
/** @typedef {import('./server-process.js').RunningServer} RunningServer */

/** @param {Page} page */
const commands = (page) => page.getByRole('button', { name: 'Change the commands on alice-laptop · api' });

/** @param {Page} page */
const code = (page) => page.getByRole('textbox', { name: 'Code from the terminal of yw run listen' });

/** Signs alice in and asks for the commands of the machine. @param {Page} page @param {RunningServer} yw */
async function askForCommands(page, yw) {
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/settings`);
  await commands(page).click();
  await expect(code(page)).toBeFocused();
}

/** Opens the form of the commands with the code. @param {Page} page @param {RunningServer} yw @returns {Promise<Locator>} */
async function openForm(page, yw) {
  await askForCommands(page, yw);
  await page.keyboard.type(CODE);
  await page.keyboard.press('Enter');
  const form = page.getByRole('form', { name: 'Commands of the runs there' });
  await expect(form).toBeVisible();
  return form;
}

/** A part of the form. @param {Locator} form @param {string} name */
const part = (form, name) => form.getByRole('group', { name, exact: true });

/** What the fields of a part hold, from the top. @param {Locator} within */
const held = (within) => within.getByRole('textbox').evaluateAll((all) => all.map((one) => (/** @type {HTMLInputElement | HTMLTextAreaElement} */ (one)).value));

test('a machine that takes no commands from the browser says how to have it take them', async ({ page, yw }) => {
  const machine = await takesCommands(yw.url, yw.adminToken);
  machine.says = { shows_setup: true };
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/settings`);
  await expect(page.getByText(/commands of this machine are changed in its files.*yw run listen --commands-from-browser/)).toBeVisible();
  await expect(page.getByRole('button', { name: 'Change how runs work on alice-laptop · api' })).toBeVisible();
  await expect(commands(page)).toHaveCount(0);
  await machine.stop();
});

test('a wrong code opens nothing, and the right one after it opens the commands as they stand and goes nowhere', async ({ page, yw }) => {
  const machine = await takesCommands(yw.url, yw.adminToken);
  /** @type {string[]} */
  const sent = [];
  page.on('request', (request) => sent.push([request.url(), request.postData() ?? '', JSON.stringify(request.headers())].join('\n')));
  await askForCommands(page, yw);
  await code(page).fill('2345-6789-ABCD-EFGH');
  await page.keyboard.press('Enter');
  await expect(page.getByText('Not this code.')).toBeVisible();
  await expect(code(page)).toBeFocused();
  await expect(code(page)).toHaveValue('2345-6789-ABCD-EFGH');
  expect(await page.content()).not.toContain('./check');

  await code(page).fill(CODE);
  await page.getByRole('button', { name: 'Open' }).click();
  const form = page.getByRole('form', { name: 'Commands of the runs there' });
  await expect(form).toBeVisible();
  expect(await held(part(form, 'Checks'))).toEqual(['unit', './check unit', 'lint', './check lint', 'types', './check types']);
  expect(await held(part(form, 'Variables passed on'))).toEqual(['EXAMPLE_HOME']);

  const kept = await page.evaluate(() => JSON.stringify([{ ...localStorage }, { ...sessionStorage }, location.href, document.documentElement.outerHTML]));
  const signs = CODE.replaceAll('-', '');
  for (const text of [kept, ...sent]) {
    expect(text.toUpperCase().replaceAll('-', '')).not.toContain(signs);
  }
  expect(sent.some((text) => text.includes('"want":"sealed"'))).toBe(true);
  await machine.stop();
});

test('a change the machine did not tell of is looked after, and what stands there now is said', async ({ page, yw }) => {
  const machine = await takesCommands(yw.url, yw.adminToken);
  const release = { rows: [named('unit', './check all')] };
  machine.change = () => {
    machine.read = { stands: stands({ checks: release, digest: 'b'.repeat(64) }) };
    return undefined;
  };
  const form = await openForm(page, yw);
  // The server forgets an ask that was not answered within a minute.
  await page.route('**/ui/api/run-listeners/*/asks/*', (route) => (route.request().url().endsWith(`/${machine.asked[0]?.id}`)
    ? route.fulfill({ status: 404, json: { error: { code: 'not_found', message: 'Nothing waits by that number.', details: {} } } })
    : route.fallback()));
  await part(form, 'Checks').getByRole('textbox', { name: 'Name of row 1' }).fill('units');
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(form.getByRole('alert')).toContainText('Not saved. The file changed after you opened it.');
  await expect(part(form, 'Checks').getByText('The file says now: unit: ./check all')).toBeVisible();
  expect((await held(part(form, 'Checks')))[0]).toBe('units');
  await machine.stop();
});

test('after a change answered without the seal it is not known whether it was saved, and the machine can be asked again or left', async ({ page, yw }) => {
  const machine = await takesCommands(yw.url, yw.adminToken);
  const form = await openForm(page, yw);
  machine.isClosed = true;
  await part(form, 'Checks').getByRole('textbox', { name: 'Name of row 1' }).fill('units');
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(form.getByRole('alert')).toContainText(/^It is not known whether this was saved\. .*takes no commands from here now/);
  await expect(form.getByRole('button', { name: 'Look again' })).toBeEnabled();
  await expect(code(page)).toBeEditable();
  await form.getByRole('button', { name: 'Cancel' }).click();
  await expect(form).toHaveCount(0);
  await expect(commands(page)).toBeFocused();
  await machine.stop();
});

test('on a phone a long command wraps, and a row goes down from the keyboard with the focus on it', async ({ page, yw }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const machine = await takesCommands(yw.url, yw.adminToken);
  const long = `./check ${'x'.repeat(192)}`;
  machine.read = { stands: stands({ checks: { rows: [named('long', long), named('unit', './check unit'), named('lint', './check lint')] } }) };
  const checks = part(await openForm(page, yw), 'Checks');
  const widths = await page.evaluate(() => [document.documentElement.scrollWidth, document.documentElement.clientWidth]);
  expect(widths[0]).toBe(widths[1]);
  const field = checks.getByRole('textbox', { name: 'Command of row 1' });
  expect(await field.evaluate((one) => [one.scrollWidth <= one.clientWidth, one.scrollHeight <= one.clientHeight + 1])).toEqual([true, true]);

  await field.focus();
  await page.keyboard.press('Tab');
  await expect(checks.getByRole('button', { name: 'Move long down' })).toBeFocused();
  await page.keyboard.press('Enter');
  expect(await held(checks)).toEqual(['unit', './check unit', 'long', long, 'lint', './check lint']);
  await expect(checks.getByRole('button', { name: 'Move long down' })).toBeFocused();
  await page.keyboard.press('Enter');
  expect((await held(checks)).slice(-2)).toEqual(['long', long]);
  await expect(checks.getByRole('button', { name: 'Move long down' })).toBeDisabled();
  await expect(checks.getByRole('button', { name: 'Move long up' })).toBeFocused();
  await machine.stop();
});

test('a removed row leaves the focus to the one that takes its place, and the last one to the way to add another', async ({ page, yw }) => {
  const machine = await takesCommands(yw.url, yw.adminToken);
  const checks = part(await openForm(page, yw), 'Checks');
  await checks.getByRole('button', { name: 'Remove lint' }).click();
  await expect(checks.getByRole('textbox', { name: 'Name of row 2' })).toBeFocused();
  await expect(checks.getByRole('textbox', { name: 'Name of row 2' })).toHaveValue('types');
  await checks.getByRole('button', { name: 'Remove types' }).click();
  await expect(checks.getByRole('button', { name: 'Add a check' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(checks.getByRole('textbox', { name: 'Name of row 2' })).toBeFocused();
  await machine.stop();
});

test('a refused field says why and takes the focus, and runs in the way are named before the change is made despite them', async ({ page, yw }) => {
  const machine = await takesCommands(yw.url, yw.adminToken);
  machine.change = ({ wanted, despite }) => {
    const [row] = wanted?.copy ?? [];
    if (row !== undefined && 'text' in row && row.text === '.git/config') {
      return { refused: { field: { place: { part: 'copy', row: 0 }, why: { path: 'gits_own' } } } };
    }
    return despite === undefined
      ? { refused: { runs_at_work: { runs: [{ run: 'r-0123456789ab', why: 'led_by_an_older_yw' }] } } }
      : { stands: stands() };
  };
  const form = await openForm(page, yw);
  await part(form, 'Files copied into a run’s tree').getByRole('button', { name: 'Add a path' }).click();
  await page.keyboard.type('.git/config');
  await page.keyboard.press('Enter');
  const path = form.getByRole('textbox', { name: 'Path 1' });
  await expect(path).toHaveAccessibleDescription(/Git keeps its own files there/);
  await expect(path).toHaveAttribute('aria-invalid', 'true');
  await expect(path).toBeFocused();

  await path.fill('local.conf');
  await page.keyboard.press('Enter');
  const inTheWay = form.getByRole('alert').filter({ hasText: 'r-0123456789ab' });
  await expect(inTheWay).toBeFocused();
  await expect(form.getByRole('button', { name: 'Save', exact: true })).toHaveCount(0);
  await form.getByRole('button', { name: 'Save anyway' }).click();
  await expect(page.getByRole('status').filter({ hasText: 'Saved.' })).toBeVisible();
  await expect(commands(page)).toBeFocused();
  expect(machine.asked.at(-1)?.despite).toEqual(['r-0123456789ab']);
  await machine.stop();
});

test('a command that has signs nobody sees says so at its field', async ({ page, yw }) => {
  const machine = await takesCommands(yw.url, yw.adminToken);
  const checks = part(await openForm(page, yw), 'Checks');
  const field = checks.getByRole('textbox', { name: 'Command of row 1' });
  await expect(field).toHaveAccessibleDescription('');
  await field.fill('./check unit\u200b');
  await expect(field).toHaveAccessibleDescription(/signs here that you do not see/);
  await machine.stop();
});
