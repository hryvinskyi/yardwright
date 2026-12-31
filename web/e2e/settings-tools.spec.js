// @ts-check
/**
 * Changing what the agents of a machine are given beside their work, in a real browser against the real server;
 * the machine is played by the calls it makes, with the seal of its code. Only the code opens the form. A person
 * adds a variable and a tool server, gives both to the agent of a profile, and finds them there when they look
 * again; none of it leaves the page unsealed. Where the program of an agent takes neither, the form says so, and
 * what the file gives the agent can only be taken out. On a phone everything wraps and is reached from the
 * keyboard.
 */

import { expect, test } from './fixtures.js';
import { CODE, program, reviews, takesCommands, toolsStand, works } from './sealed-machine.js';
import { signIn } from './sign-in.js';

/** @typedef {import('@playwright/test').Page} Page */
/** @typedef {import('@playwright/test').Locator} Locator */

/** @param {Page} page */
const tools = (page) => page.getByRole('button', { name: 'Change what the agents get on alice-laptop · api' });

/** @param {Page} page */
const formOn = (page) => page.getByRole('form', { name: 'What the agents get there' });

/** Signs a member in and asks for what their agents get. @param {Page} page @param {string} url @param {string} token */
async function ask(page, url, token) {
  await signIn(page, url, token);
  await page.goto(`${url}/ui/settings`);
  await tools(page).click();
  await expect(page.getByRole('textbox', { name: 'Code from the terminal of yw run listen' })).toBeFocused();
}

/** Types the code, and waits for the form. @param {Page} page */
async function enter(page) {
  await page.keyboard.type(CODE);
  await page.keyboard.press('Enter');
  await expect(formOn(page)).toBeVisible();
  return formOn(page);
}

/** The profile of that name. @param {Locator} form @param {string} name */
const profile = (form, name) => form.locator('details').filter({ has: form.page().locator('summary b', { hasText: new RegExp(`^${name}$`) }) });

/** What is said and typed of an agent. @param {Locator} within @param {'Work' | 'Review'} name */
const agent = (within, name) => within.getByRole('group', { name, exact: true });

test('with the code of the machine a variable and a tool server are added, given to a profile and found there again, and none of it goes unsealed', async ({ page, yw }) => {
  const { url, memberToken: bob } = yw;
  const machine = await takesCommands(url, bob);
  /** @type {string[]} */
  const sent = [];
  page.on('request', (request) => sent.push([request.url(), request.postData() ?? ''].join('\n')));
  const added = program('files', './bin/files-tools', ['--root', '/srv/my files']);
  const saved = { stands: toolsStand({
    servers: { rows: [program('tracker', './bin/tracker-tools'), added] },
    agents: [works(null, { servers: ['tracker'] }), reviews(null), works('quick', { environment: { rows: [{ name: 'ORDERS_MODE', value: 'opal-lantern' }] }, servers: ['files'] })],
  }) };
  machine.tools.change = ({ wanted }) => {
    if (JSON.stringify(wanted).includes('GIT_DIR')) {
      return { refused: { field: { place: { part: 'agents', row: 0, field: 'variable', item: 0 }, why: 'reserved' } } };
    }
    machine.tools.read = saved;
    return saved;
  };

  await ask(page, url, bob);
  await expect(formOn(page)).toHaveCount(0);
  expect(await page.content()).not.toContain('tracker-tools');
  const form = await enter(page);
  await form.getByRole('button', { name: 'Add a tool server' }).click();
  await page.keyboard.type('files');
  const server = form.getByRole('group', { name: 'files', exact: true });
  await server.getByRole('textbox', { name: 'Program' }).fill('./bin/files-tools');
  await server.getByRole('textbox', { name: 'Arguments' }).fill('--root\n/srv/my files');
  await profile(form, 'quick').locator('summary').click();
  const quick = agent(profile(form, 'quick'), 'Work');
  await quick.getByRole('button', { name: 'Add a variable' }).click();
  await page.keyboard.type('GIT_DIR');
  await page.keyboard.press('Tab');
  await page.keyboard.type('opal-lantern');
  await quick.getByRole('checkbox', { name: 'files' }).check();
  await form.getByRole('button', { name: 'Save' }).click();
  const name = quick.getByRole('textbox', { name: 'Name of variable 1' });
  await expect(name).toBeFocused();
  await expect(name).toHaveAccessibleDescription(/no agent is given/);

  await name.fill('ORDERS_MODE');
  expect(await page.locator('[title*="opal-lantern"], [aria-label*="opal-lantern"]').count()).toBe(0);
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(page.getByRole('status').filter({ hasText: 'Saved. The runs that begin next give their agents this.' })).toBeVisible();
  await expect(tools(page)).toBeFocused();
  expect(machine.tools.asked.at(-1)?.wanted).toEqual({
    servers: [{ was: 0, ...program('tracker', './bin/tracker-tools') }, { was: null, ...added }],
    agents: [{ agent: { profile: 'quick', role: 'implementer' }, environment: [{ was: null, name: 'ORDERS_MODE', value: 'opal-lantern' }], servers: ['files'] }],
  });

  await tools(page).click();
  await expect(profile(form, 'quick').locator('summary')).toContainText('1 variable, files');
  await profile(form, 'quick').locator('summary').click();
  await expect(quick.getByRole('textbox', { name: 'Value of variable 1' })).toHaveValue('opal-lantern');
  await expect(quick.getByRole('checkbox', { name: 'files' })).toBeChecked();
  await expect(server.getByRole('textbox', { name: 'Arguments' })).toHaveValue('--root\n/srv/my files');

  const kept = await page.evaluate(() => JSON.stringify([{ ...localStorage }, { ...sessionStorage }, location.href]));
  for (const text of [kept, ...sent]) {
    expect(text).not.toMatch(/ORDERS_MODE|GIT_DIR|opal-lantern|files-tools/);
  }
  expect(sent.some((text) => text.includes('"want":"sealed"'))).toBe(true);
  await machine.stop();
});

test('an agent whose program takes neither has no field for them, and what the file gives it can only be taken out', async ({ page, yw }) => {
  const machine = await takesCommands(yw.url, yw.adminToken);
  const takesNone = { takes_no_variables: 'Delta', takes_no_servers: 'Delta' };
  machine.tools.read = { stands: toolsStand({ agents: [
    works(null, takesNone),
    reviews(null),
    works('quick', { ...takesNone, environment: { rows: [{ name: 'LOG_LEVEL', value: 'debug' }] }, servers: ['tracker'] }),
  ] }) };
  await ask(page, yw.url, yw.adminToken);
  const form = await enter(page);
  const usual = agent(form, 'Work').first();
  await expect(usual).toContainText('Delta takes no variables');
  await expect(usual).toContainText('Delta takes no tool servers');
  await expect(usual.locator('button, input, textarea')).toHaveCount(0);
  await expect(agent(form, 'Review').first()).toContainText('An agent that reviews is given no tool servers.');
  await expect(agent(form, 'Review').first().getByRole('checkbox')).toHaveCount(0);

  await profile(form, 'quick').locator('summary').click();
  const quick = agent(profile(form, 'quick'), 'Work');
  await expect(quick.getByRole('textbox', { name: 'Value of variable 1' })).not.toBeEditable();
  await expect(quick.getByRole('button', { name: 'Add a variable' })).toHaveCount(0);
  await quick.getByRole('button', { name: 'Remove LOG_LEVEL' }).click();
  await quick.getByRole('checkbox', { name: 'tracker' }).uncheck();
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(page.getByRole('status').filter({ hasText: 'Saved.' })).toBeVisible();
  expect(machine.tools.asked[0]?.wanted).toEqual({ servers: null, agents: [{ agent: { profile: 'quick', role: 'implementer' }, environment: [], servers: [] }] });
  await machine.stop();
});

test('on a phone long names and values wrap, and rows are filled and removed from the keyboard with the focus on the next one', async ({ page, yw }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const machine = await takesCommands(yw.url, yw.adminToken);
  const long = 's'.repeat(40);
  const value = 'x'.repeat(300);
  machine.tools.read = { stands: toolsStand({
    servers: { rows: [program(long, `./bin/${'y'.repeat(200)}`), { name: 'docs', is: { address: { url: `https://docs.example.com/${'z'.repeat(200)}`, headers: [{ name: 'Authorization', variable: 'DOCS_KEY' }] } } }] },
    agents: [works(null, { environment: { rows: [{ name: 'LOG_LEVEL', value }, { name: 'ORDERS_MODE', value: 'fast' }] }, servers: [long, 'docs'] }), reviews(null)],
  }) };
  await ask(page, yw.url, yw.adminToken);
  const form = await enter(page);
  const widths = await page.evaluate(() => [document.documentElement.scrollWidth, document.documentElement.clientWidth]);
  expect(widths[0]).toBe(widths[1]);
  const work = agent(form, 'Work').first();
  const values = work.getByRole('textbox', { name: 'Value of variable 1' });
  expect(await values.evaluate((one) => [one.scrollWidth <= one.clientWidth, one.scrollHeight <= one.clientHeight + 1])).toEqual([true, true]);

  await work.getByRole('textbox', { name: 'Name of variable 1' }).focus();
  await page.keyboard.press('Tab');
  await expect(values).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(work.getByRole('button', { name: 'Remove LOG_LEVEL' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(work.getByRole('textbox', { name: 'Name of variable 1' })).toBeFocused();
  await expect(work.getByRole('textbox', { name: 'Name of variable 1' })).toHaveValue('ORDERS_MODE');
  await work.getByRole('button', { name: 'Remove ORDERS_MODE' }).press('Enter');
  await expect(work.getByRole('button', { name: 'Add a variable' })).toBeFocused();
  await page.keyboard.press('Tab');
  await expect(work.getByRole('checkbox', { name: long })).toBeFocused();
  await page.keyboard.press('Space');
  await expect(work.getByRole('checkbox', { name: long })).not.toBeChecked();

  await form.getByRole('button', { name: `Remove ${long}` }).press('Enter');
  await expect(form.getByRole('textbox', { name: 'Name', exact: true })).toBeFocused();
  await expect(work.getByRole('checkbox')).toHaveCount(1);

  const name = form.getByRole('textbox', { name: 'Name', exact: true });
  await name.fill('');
  await form.getByRole('textbox', { name: 'Variable of header 1' }).focus();
  await name.evaluate((one) => window.scrollBy({ top: one.getBoundingClientRect().top - 20, behavior: 'instant' }));
  await page.keyboard.press('Enter');
  await expect(name).toBeFocused();
  expect(await name.evaluate((one) => {
    const { left, top } = one.getBoundingClientRect();
    return document.elementFromPoint(left + 20, top + 2) === one;
  }), 'the heading of the page does not cover what was refused').toBe(true);
  await machine.stop();
});
