// @ts-check
/**
 * Making the run settings of a machine from what its project says, in a real browser against the real server;
 * the machine is played by the calls it makes, with the seal of its code. What is ticked is told as it will
 * stand in the file, and nothing else is asked for. What the machine refuses is said where it was chosen, and
 * a project that changed meanwhile is shown anew beside the choice. On a phone a large project fits.
 */

import { expect, test } from './fixtures.js';
import { CODE, projectStands, proposed, takesCommands } from './sealed-machine.js';
import { signIn } from './sign-in.js';

/** @typedef {import('@playwright/test').Page} Page */
/** @typedef {import('@playwright/test').Locator} Locator */
/** @typedef {import('./server-process.js').RunningServer} RunningServer */

/** @param {Page} page */
const look = (page) => page.getByRole('button', { name: 'Look at the project on alice-laptop · api' });

/** Has the machine look at its project, with the code. @param {Page} page @param {RunningServer} yw @returns {Promise<Locator>} */
async function openForm(page, yw) {
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/settings`);
  await look(page).click();
  await expect(page.getByRole('textbox', { name: 'Code from the terminal of yw run listen' })).toBeFocused();
  await page.keyboard.type(CODE);
  await page.keyboard.press('Enter');
  const form = page.getByRole('form', { name: 'The project there' });
  await expect(form).toBeVisible();
  return form;
}

/** What is told of the file. @param {Locator} form */
const becomes = (form) => form.locator('section').filter({ has: form.page().getByRole('heading', { name: 'What changes in .git/yw/run.toml' }) }).getByRole('listitem');

/** @param {Locator} form @param {string} name */
const tick = (form, name) => form.getByRole('checkbox', { name: new RegExp(`^${name} `) });

test('a checkout without run settings gets them from what is ticked and what is added, and nothing else is asked for', async ({ page, yw }) => {
  const machine = await takesCommands(yw.url, yw.adminToken);
  const install = proposed('install', 'npm ci', { id: 'prepare:.:npm', part: 'prepare', name: '' });
  const base = { unsaid: { why: { unknown: 'upstream' } } };
  machine.project.read = { stands: projectStands({ base, proposals: [...[projectStands().proposals].flat(), install] }) };
  const form = await openForm(page, yw);
  await expect(becomes(form)).toHaveText(['Checks · test npm test', 'Checks · lint npm run lint', 'Before the work · install npm ci']);
  await expect(form.getByText('base = "upstream/<branch>"')).toBeVisible();
  await tick(form, 'lint').uncheck();
  await form.getByRole('textbox', { name: 'Command for test' }).fill('npm test -- --ci');
  await form.getByRole('button', { name: 'Add a check of your own' }).click();
  await expect(form.getByRole('textbox', { name: 'Name of your check 1' })).toBeFocused();
  await page.keyboard.type('types');
  await form.getByRole('textbox', { name: 'Command of your check 1' }).fill('./check types');
  await expect(becomes(form)).toHaveText(['Checks · test npm test -- --ci', 'Before the work · install npm ci', 'Checks · types ./check types']);
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(page.getByText('Saved. No run can begin until .git/yw/run.toml names the branch. Write there, under [run]: base = "upstream/<branch>"')).toBeVisible();
  await expect(look(page)).toBeFocused();
  expect(machine.project.asked.map(({ seen, wanted }) => ({ seen, wanted }))).toEqual([{
    seen: '1'.repeat(64),
    wanted: {
      proposals: { 'check:.:npm:test': { set: 'npm test -- --ci' }, 'check:.:npm:lint': 'leave', 'prepare:.:npm': 'take' },
      checks: [{ name: 'types', command: './check types' }],
    },
  }]);
  await machine.stop();
});

test('what the machine refuses is said where it was chosen, with the focus there', async ({ page, yw }) => {
  const machine = await takesCommands(yw.url, yw.adminToken);
  const form = await openForm(page, yw);
  machine.project.change = () => ({ refused: { choice: { row: { name: 'lint', place: { part: 'checks', row: 1, field: 'command' }, why: 'long' } } } });
  await form.getByRole('button', { name: 'Save' }).click();
  const command = form.getByRole('textbox', { name: 'Command for lint' });
  await expect(command).toBeFocused();
  await expect(command).toHaveAccessibleDescription('This is longer than 1000 bytes.');

  machine.project.change = () => ({ refused: { choice: 'no_check' } });
  await tick(form, 'lint').uncheck();
  await tick(form, 'test').uncheck();
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(form.getByRole('group', { name: 'Checks', exact: true })).toBeFocused();
  await expect(form.getByRole('group', { name: 'Checks', exact: true })).toHaveAccessibleDescription(/A run needs one check at least\./);
  await machine.stop();
});

test('a project that changed meanwhile is shown as it stands now, and what was chosen stays', async ({ page, yw }) => {
  const machine = await takesCommands(yw.url, yw.adminToken);
  const form = await openForm(page, yw);
  await tick(form, 'lint').uncheck();
  await form.getByRole('textbox', { name: 'Command for test' }).fill('npm test -- --ci');
  const later = { has_settings: true, digest: '2'.repeat(64) };
  machine.project.change = () => ({ refused: { changed: projectStands({ ...later, proposals: [proposed('test', 'npm run test:all'), proposed('lint', 'npm run lint'), proposed('types', 'npm run types')] }) } });
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(form.getByRole('alert')).toContainText('The project or its settings changed after you opened this.');
  await expect(tick(form, 'lint')).not.toBeChecked();
  await expect(form.getByRole('textbox', { name: 'Command for test' })).toHaveValue('npm test -- --ci');
  await expect(tick(form, 'types')).toBeChecked();
  machine.project.change = () => ({ stands: projectStands({ ...later, proposals: [] }) });
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(page.getByText('Saved. The runs that begin next use what .git/yw/run.toml says now.')).toBeVisible();
  expect(machine.project.asked.map(({ seen }) => seen)).toEqual(['1'.repeat(64), '2'.repeat(64)]);
  await machine.stop();
});

test('on a phone a large project fits, and one of several commands is taken with a press', async ({ page, yw }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const machine = await takesCommands(yw.url, yw.adminToken);
  const long = `npm run test -- ${'x'.repeat(200)}`;
  const folders = Array.from({ length: 40 }, (_, at) => `packages/${'deep-'.repeat(12)}${at}`);
  machine.project.read = { stands: projectStands({
    components: folders.map((root) => ({ root, kind: 'npm', name: null, file: `${root}/package.json`, packages: 3, is_known: true })),
    proposals: [
      proposed('unit', '', { commands: ['npm test', long].map((text) => ({ text, program: 'npm', is_here: true })), certainty: 'unclear', is_marked: false }),
      ...folders.map((root, at) => proposed(`test-${at}`, `cd ${root} && npm test`, { id: `check:${root}:npm:test`, root, is_marked: false })),
    ],
  }) };
  const form = await openForm(page, yw);
  const widths = await page.evaluate(() => [document.documentElement.scrollWidth, document.documentElement.clientWidth]);
  expect(widths[0]).toBe(widths[1]);
  await form.getByRole('group', { name: 'Commands for unit' }).getByRole('button', { name: long }).click();
  await expect(tick(form, 'unit')).toBeChecked();
  await expect(form.getByRole('textbox', { name: 'Command for unit' })).toHaveValue(long);
  await expect(becomes(form)).toHaveText([`Checks · unit ${long}`]);
  await machine.stop();
});

test('where there is nothing to show, the command that tells why in the terminal is named', async ({ page, yw }) => {
  const machine = await takesCommands(yw.url, yw.adminToken);
  machine.project.read = { closed: 'no_look' };
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/settings`);
  await look(page).click();
  await page.keyboard.type(CODE);
  await page.keyboard.press('Enter');
  await expect(page.getByText('The machine could not look at its project: Git failed there, or took too long.')).toBeVisible();
  await expect(page.getByText('yw init --look')).toBeVisible();
  await machine.stop();
});
