// @ts-check
/**
 * Changing how the runs of a machine work, in a real browser against the real server; the machine is
 * played by the calls it makes. A profile is copied, changed and deleted, and the form that starts a run
 * offers what the machine names then. What an agent is given beside its work is said to stay with it, or to go with its
 * profile, by the file, as this machine has no form for that. What a pull request looks like is chosen, and is there after a
 * reload; no template can be chosen for a text that is not told. When the file changed meanwhile, or the
 * machine stopped listening, what was typed stays and the page says what happened. A refused field says
 * why and takes the focus, also in a profile that was folded, and a profile never folds by itself. A change nobody answered is looked after, and one that was made is told as
 * saved. A machine with an older yw says how to update it. An address that names the machines shows them also when
 * they are read late, unless the person has gone elsewhere on the page by then.
 */

import { expect, test } from './fixtures.js';
import { agent, setUp, setup, stands } from './setup-machine.js';
import { signIn } from './sign-in.js';
import { applySettings, importItems, widgetsSettings } from './yw-api.js';

/** @typedef {import('@playwright/test').Page} Page */
/** @typedef {import('@playwright/test').Locator} Locator */
/** @typedef {import('./server-process.js').RunningServer} RunningServer */

/** An agent as the machine tells the board of it. @param {string} program */
const told = (program) => ({ ready: { implementer: { program: 'Alpha' }, reviewer: { ready: { program } } } });

/** @param {Page} page */
const change = (page) => page.getByRole('button', { name: 'Change how runs work on alice-laptop · api' });

/** Signs alice in and opens the form of the machine. @param {Page} page @param {RunningServer} yw @returns {Promise<Locator>} */
async function openForm(page, yw) {
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/settings`);
  await change(page).click();
  const form = page.getByRole('form', { name: 'How runs work there' });
  await expect(form).toBeVisible();
  return form;
}

/** The part of a form that names one of the two agents. @param {Locator} within @param {string} name */
const role = (within, name) => within.getByRole('group', { name, exact: true });

/** The profile of that name, or the one that has none yet. @param {Locator} form @param {string} name */
const profile = (form, name) => form.locator('details').filter({ has: form.page().locator('summary b', { hasText: new RegExp(`^${name}$`) }) });

test('a profile that was copied, changed and saved is what a run can be started with, and the deleted one is not', async ({ page, yw }) => {
  const { url, adminToken: token } = yw;
  await applySettings(url, token, widgetsSettings());
  const [item] = await importItems(url, token, [{ ref: 'gh:acme/widgets#42', title: 'Export orders as CSV', priority: 1, areas_hint: ['api:billing'] }]);
  const machine = await setUp(url, token);
  machine.says = { shows_setup: true, agents: { usual: told('Beta'), profiles: { careful: told('Beta') } } };
  machine.read = { stands: stands(setup({
    implementer: agent('alpha', { has_variables: true }),
    profiles: {
      careful: { implementer: null, reviewer: agent('beta', { effort: 'high', has_variables: true }) },
      night: { implementer: agent('alpha', { has_variables: true, has_tool_servers: true }), reviewer: null },
    },
  })) };
  machine.change = () => {
    machine.says = { shows_setup: true, agents: { usual: told('Beta'), profiles: { quick: told('Alpha') } } };
    return { stands: stands(setup()) };
  };

  const form = await openForm(page, yw);
  const stay = 'Its variables are set in .git/yw/run.toml on that machine and stay.';
  await expect(role(form, 'Work').first()).toContainText(stay);
  await profile(form, 'careful').locator('summary').click();
  await expect(role(profile(form, 'careful'), 'Review')).toContainText(stay);
  await profile(form, 'night').locator('summary').click();
  await form.getByRole('button', { name: 'Delete night' }).click();
  await expect(form.getByText('Saving deletes the profile night with the variables and tool servers that .git/yw/run.toml on that machine sets for it.')).toBeVisible();
  await form.getByRole('button', { name: 'Copy careful' }).click();
  const copy = profile(form, 'A new profile');
  await expect(copy.getByRole('textbox', { name: 'Name' })).toBeFocused();
  await page.keyboard.type('quick');
  await role(profile(form, 'quick'), 'Review').getByRole('combobox', { name: 'Program' }).selectOption('Alpha');
  await form.getByRole('button', { name: 'Delete careful' }).click();
  await expect(profile(form, 'quick').locator('summary')).toBeFocused();
  await form.getByRole('button', { name: 'Save' }).click();

  await expect(page.getByRole('status').filter({ hasText: 'Saved.' })).toBeVisible();
  await expect(change(page)).toBeFocused();
  await expect(page.getByRole('term').filter({ hasText: 'quick' })).toBeVisible();
  expect(machine.asked.map(({ wanted }) => wanted.profiles)).toEqual([[
    { name: 'quick', was: 'careful', implementer: 'left', reviewer: { agent: { program: 'alpha', model: null, effort: 'high' } } },
  ]]);

  await page.goto(`${url}/ui/kanban/items/${item}`);
  await page.getByRole('dialog', { name: 'Item widgets#42' }).getByRole('button', { name: 'Claim it…' }).click();
  const which = page.getByRole('dialog', { name: 'Claim widgets#42' }).getByRole('group', { name: 'Which agents' });
  await expect(which.getByRole('radio')).toHaveCount(2);
  await expect(which.getByRole('radio', { name: 'quick' })).toBeEnabled();
  await machine.stop();
});

test('the model of an agent is offered from those the machine knows for its program, and any other is saved too', async ({ page, yw }) => {
  const machine = await setUp(yw.url, yw.adminToken);
  const programs = [
    { id: 'alpha', name: 'Alpha', efforts: [], models: ['example-model', 'example-quick'], is_explicit: false },
    { id: 'beta', name: 'Beta', efforts: [], is_explicit: false },
  ];
  const says = setup({ implementer: agent('alpha'), reviewer: agent('beta'), profiles: {} });
  machine.read = { stands: stands(says, { programs }) };
  machine.change = () => ({ stands: stands(says, { programs }) });

  const form = await openForm(page, yw);
  // A field with a list is a combobox to whoever looks for it by its role, and one without is a text box.
  await expect(role(form, 'Review').getByRole('textbox', { name: 'Model' })).toBeVisible();
  const work = role(form, 'Work');
  const model = work.getByRole('combobox', { name: 'Model' });
  /** What the browser offers in the field. */
  const offered = () => model.evaluate((field) => (field instanceof HTMLInputElement ? [...field.list?.options ?? []].map(({ value }) => value) : null));
  expect(await offered()).toEqual(['example-model', 'example-quick']);

  await work.getByRole('combobox', { name: 'Program' }).selectOption('Beta');
  await expect(work.getByRole('textbox', { name: 'Model' })).toBeVisible();
  await work.getByRole('combobox', { name: 'Program' }).selectOption('Alpha');
  await model.fill('example-of-my-own');
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(page.getByRole('status').filter({ hasText: 'Saved.' })).toBeVisible();
  expect(machine.asked[0]?.wanted.implementer).toEqual({ program: 'alpha', model: 'example-of-my-own', effort: null });
  await machine.stop();
});

test('what a pull request looks like is there after a reload, and a template only with the text it is filled by', async ({ page, yw }) => {
  const machine = await setUp(yw.url, yw.adminToken);
  machine.change = ({ wanted: { pull_request: { own_template: text, ...look } } }) => {
    machine.read = { stands: stands(setup({ pull_request: { ...look, own_template: { text } } })) };
    return machine.read;
  };

  const form = await openForm(page, yw);
  const template = form.getByRole('combobox', { name: 'Template of that text' });
  await expect(template).toBeDisabled();
  await expect(template).toHaveAccessibleDescription(/tick the box above first/);
  await expect(form.getByRole('textbox', { name: 'Work begins from' })).toHaveAccessibleDescription(/On the remote origin, which only the file changes/);
  await form.getByRole('checkbox', { name: 'Tell why the change is made and what it brings' }).check();
  await template.selectOption('Mine');
  await expect(form.getByRole('status').filter({ hasText: 'A yw older than this one cannot read such a file' })).toBeVisible();
  await form.getByRole('textbox', { name: 'My template' }).fill('## What\n\n## Why');
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(page.getByRole('status').filter({ hasText: 'Saved.' })).toBeVisible();

  await page.reload();
  await change(page).click();
  await expect(form.getByRole('checkbox', { name: 'Tell why the change is made and what it brings' })).toBeChecked();
  await expect(template).toHaveValue('own');
  await expect(form.getByRole('textbox', { name: 'My template' })).toHaveValue('## What\n\n## Why');
  await machine.stop();
});

test('what was typed stays when the file changed meanwhile and when a field is refused, with what is said beside it', async ({ page, yw }) => {
  const machine = await setUp(yw.url, yw.adminToken);
  const now = setup({ base: { remote: { remote: 'origin', branch: 'release' } }, reviewer: agent('beta') });
  machine.change = ({ seen }) => (seen === 'a'.repeat(64)
    ? { refused: { changed: stands(now, { digest: 'b'.repeat(64) }) } }
    : { refused: { field: { field: 'base', why: 'There is no branch next on origin.' } } });

  const form = await openForm(page, yw);
  const base = form.getByRole('textbox', { name: 'Work begins from' });
  await base.fill('next');
  await base.press('Enter');
  await expect(form.getByRole('alert')).toContainText('Not saved. The file changed after you opened it.');
  await expect(base).toHaveValue('next');
  await expect(base).toHaveAccessibleDescription(/The file says now: release/);
  await expect(role(form, 'Review').first().getByRole('combobox', { name: 'Program' })).toHaveValue('beta');

  await form.getByRole('button', { name: 'Save' }).click();
  await expect(form.getByText('There is no branch next on origin.')).toBeVisible();
  await expect(base).toBeFocused();
  await expect(base).toHaveAttribute('aria-invalid', 'true');
  await expect(base).toHaveValue('next');

  await machine.stop();
  await form.getByRole('button', { name: 'Cancel' }).click();
  await expect(change(page)).toBeFocused();
});

test('what only the file can change is named beside what was typed, and nothing is left to save', async ({ page, yw }) => {
  const machine = await setUp(yw.url, yw.adminToken);
  const careful = { implementer: null, reviewer: agent('beta', { model: 'beta-2', effort: 'high', is_timed: true }) };
  machine.change = () => ({ refused: { changed: stands(setup({ base: 'in_file', profiles: { careful } }), { digest: 'b'.repeat(64) }) } });

  const form = await openForm(page, yw);
  await form.getByRole('textbox', { name: 'Work begins from' }).fill('next');
  await profile(form, 'careful').locator('summary').click();
  const review = role(profile(form, 'careful'), 'Review');
  await review.getByRole('textbox', { name: 'Model' }).fill('beta-2');
  await profile(form, 'careful').locator('summary').click();
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(form.getByRole('alert')).toContainText('this form cannot change it. Look it over, then press Cancel.');
  await expect(form.getByText('You typed next as the branch that the work begins from.')).toBeVisible();
  await expect(form.getByText('The file says now: something that only the file can change')).toBeVisible();
  await expect(review.getByText('The file says now: Beta · beta-2 · high, with a time limit, which only the file sets')).toBeVisible();

  await form.getByRole('button', { name: 'Cancel' }).click();
  await expect(change(page)).toBeFocused();
  expect(machine.asked).toHaveLength(1);
  await machine.stop();
});

test('a refused field of a folded profile is unfolded with its reason, and a profile stays open while it is typed in', async ({ page, yw }) => {
  const machine = await setUp(yw.url, yw.adminToken);
  const careful = { implementer: null, reviewer: agent('beta', { model: 'beta-2', effort: 'high' }) };
  machine.change = () => ({ refused: { changed: stands(setup({ profiles: { careful } }), { digest: 'b'.repeat(64) }) } });

  const form = await openForm(page, yw);
  await form.getByRole('button', { name: 'Add a profile' }).click();
  await page.keyboard.type('Night!');
  await profile(form, 'Night!').locator('summary').click();
  const name = profile(form, 'Night!').getByRole('textbox', { name: 'Name' });
  await expect(name).toBeHidden();
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(name).toBeFocused();
  await expect(name).toHaveAttribute('aria-invalid', 'true');

  await name.fill('night');
  await profile(form, 'careful').locator('summary').click();
  const model = role(profile(form, 'careful'), 'Review').getByRole('textbox', { name: 'Model' });
  await model.fill('beta-3');
  await profile(form, 'careful').locator('summary').click();
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(form.getByText('The file says now: Beta · beta-2 · high')).toBeVisible();
  await model.fill('beta-2');
  await expect(form.getByText('The file says now:')).toHaveCount(0);
  await expect(model).toBeFocused();
  await machine.stop();
});

test('the focus goes on at Save when the field that had it is gone from the file with its profile', async ({ page, yw }) => {
  const machine = await setUp(yw.url, yw.adminToken);
  machine.change = () => ({ refused: { changed: stands(setup({ profiles: {} }), { digest: 'b'.repeat(64) }) } });
  const form = await openForm(page, yw);
  await form.getByRole('textbox', { name: 'Work begins from' }).fill('next');
  await profile(form, 'careful').locator('summary').click();
  await profile(form, 'careful').getByRole('textbox', { name: 'Name' }).press('Enter');
  await expect(form.getByRole('alert')).toContainText('The file changed after you opened it.');
  await expect(profile(form, 'careful')).toHaveCount(0);
  await expect(form.getByRole('button', { name: 'Save' })).toBeFocused();
  await machine.stop();
});

test('why a template that yw cannot read any more is refused is said where its text was', async ({ page, yw }) => {
  const machine = await setUp(yw.url, yw.adminToken);
  const look = { describe: false, draft: false, template: 'none', own_template: 'in_file' };
  machine.change = ({ seen }) => (seen === 'a'.repeat(64)
    ? { refused: { changed: stands(setup({ pull_request: look }), { digest: 'b'.repeat(64) }) } }
    : { refused: { field: { field: 'pull_request.own_template', why: 'The file is no text.' } } });

  const form = await openForm(page, yw);
  await form.getByRole('checkbox', { name: 'Tell why the change is made and what it brings' }).check();
  await form.getByRole('combobox', { name: 'Template of that text' }).selectOption('Mine');
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(form.getByRole('alert')).toContainText('The file changed after you opened it.');
  await form.getByRole('button', { name: 'Save' }).click();
  const own = form.getByRole('group', { name: 'My template' });
  await expect(own).toContainText('The file is no text.');
  await expect(own).toBeFocused();
  await machine.stop();
});

test('a change the machine made and did not tell of is looked after until that is known, and said to be saved', async ({ page, yw }) => {
  const machine = await setUp(yw.url, yw.adminToken);
  machine.change = ({ key }) => {
    // Somebody changed the file on, so what it says does not tell.
    machine.read = { stands: stands(setup({ branch_prefix: 'agents' }), { digest: 'b'.repeat(64), made: [key] }) };
    return undefined;
  };
  const form = await openForm(page, yw);
  // The server forgets an ask that was not answered within a minute.
  await page.route('**/ui/api/run-listeners/*/asks/*', (route) => (route.request().url().endsWith(`/${machine.asked[0]?.id}`)
    ? route.fulfill({ status: 404, json: { error: { code: 'not_found', message: 'Nothing waits by that number.', details: {} } } })
    : route.fallback()));
  let isAway = true;
  await page.route('**/ui/api/run-listeners/*/asks', (route) => (isAway && route.request().postDataJSON().want === 'read'
    ? route.fulfill({ status: 409, json: { error: { code: 'nobody_listens', message: 'No checkout listens there.', details: {} } } })
    : route.fallback()));
  const base = form.getByRole('textbox', { name: 'Work begins from' });
  await base.fill('next');
  await base.press('Enter');
  await expect(form.getByRole('alert')).toContainText('It is not known whether this was saved. No checkout listens there now.');
  await expect(base).toBeDisabled();
  const again = form.getByRole('button', { name: 'Look again' });
  await expect(again).toBeFocused();
  isAway = false;
  await again.press('Enter');
  await expect(page.getByRole('status').filter({ hasText: 'Saved.' })).toBeVisible();
  // The machine is told of an ask until it answers, and the page asked for the change once.
  expect(new Set(machine.asked.map(({ id }) => id)).size).toBe(1);
  await machine.stop();
});

test('a machine that stopped listening keeps what was typed, and one with an older yw says how to update it', async ({ page, yw }) => {
  const machine = await setUp(yw.url, yw.adminToken);
  const form = await openForm(page, yw);
  await form.getByRole('textbox', { name: 'Work begins from' }).fill('next');
  await machine.stop();
  await page.route('**/ui/api/run-control', async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, json: { ...await response.json(), listeners: [] } });
  });
  await page.route('**/ui/api/run-listeners/*/asks', (route) => route.fulfill({
    status: 409, json: { error: { code: 'nobody_listens', message: 'No checkout listens there.', details: {} } },
  }));
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(form.getByRole('alert')).toContainText('Not saved. No checkout listens there now. To have it listen, run in it: yw run listen');
  await expect(page.getByText('Does not listen now')).toBeVisible();
  await expect(form.getByRole('textbox', { name: 'Work begins from' })).toHaveValue('next');

  await page.unrouteAll();
  const older = await setUp(yw.url, yw.adminToken);
  older.says = {};
  await expect(async () => {
    await page.reload();
    await expect(page.getByText(/too old to change this from here.*yw self-update/)).toBeVisible({ timeout: 500 });
  }).toPass();
  await expect(change(page)).toHaveCount(0);
  await older.stop();
});

/**
 * Opens the settings at the address of the machines, on a screen too low for all of them, and holds back what the page
 * reads.
 * @param {Page} page @param {RunningServer} yw
 * @returns {Promise<{ release: () => void, machine: Awaited<ReturnType<typeof setUp>> }>} `release` lets the page have it
 */
async function openAtMachines(page, yw) {
  const machine = await setUp(yw.url, yw.adminToken);
  await page.setViewportSize({ width: 1200, height: 420 });
  await signIn(page, yw.url, yw.adminToken);
  /** @type {() => void} */
  let release = () => {};
  const released = new Promise((resolve) => { release = () => resolve(undefined); });
  await page.route('**/ui/api/**', async (route) => {
    await released;
    await route.continue();
  });
  await page.goto(`${yw.url}/ui/settings#settings-machines`);
  await expect(page.getByRole('heading', { name: 'My machines' })).toBeInViewport();
  return { release, machine };
}

test('an address that names the machines shows them also when they are read after the page is drawn', async ({ page, yw }) => {
  const { release, machine } = await openAtMachines(page, yw);
  release();
  await expect(change(page)).toBeInViewport();
  await machine.stop();
});

test('a person who has gone elsewhere on the page is not taken back to what its address names', async ({ page, yw }) => {
  const { release, machine } = await openAtMachines(page, yw);
  const top = page.getByRole('heading', { name: 'Settings', level: 1 });
  await page.mouse.move(600, 200);
  await page.mouse.wheel(0, -5000);
  await expect(top).toBeInViewport();
  release();
  await expect(change(page)).toBeVisible();
  await expect(change(page)).not.toBeInViewport();
  await expect(top).toBeInViewport();
  await machine.stop();
});
