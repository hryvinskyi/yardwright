// @ts-check
/**
 * The files of a repository, called by `@` while a person writes: named by a machine of theirs that
 * listens, listed under their saved texts, and put in as a path. For what is said to a run they are those
 * of its tree, and for an item those of a checkout of its repository. A line under the list says whose
 * files they are, or why there are none, and nobody waits for them to write on.
 */

import { namingFiles } from './files-machine.js';
import { expect, test } from './fixtures.js';
import { openItem, part, windowOf } from './item-window.js';
import { askFromRun, hearAll, sendSteps, startRun, tellChanges } from './machine-api.js';
import { MACHINE } from './run-machine.js';
import { seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';
import { applySettings, saveText, widgetsSettings, writeNote } from './yw-api.js';

/** @typedef {import('@playwright/test').Page} Page */
/** @typedef {import('./server-process.js').RunningServer} Server */

const RUN = 'r-0123456789ab';
const STUDIO = Object.freeze({ id: '00000000000000000000000000000a12', host: 'alice-studio' });
const THERE = 'a11ce001a11ce001a11ce001a11ce001';

/** @param {Page} page */
const list = (page) => page.getByRole('listbox', { name: 'Saved texts and files' });
/** @param {Page} page */
const options = (page) => list(page).getByRole('option');
/** @param {Page} page */
const names = (page) => options(page).locator('b');
/** @param {Page} page */
const marked = (page) => list(page).getByRole('option', { selected: true });
/** What is said of the files. @param {Page} page */
const line = (page) => page.locator('.offer').getByRole('status');

/** A run of alice's on an item in `api:billing`, and the address of its window. @param {Server} yw @param {number} item */
async function runOfAlice(yw, item) {
  const report = await startRun(yw.url, yw.adminToken, item, MACHINE.host, RUN);
  await report({ state: 'implementing', machine: MACHINE });
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [{ kind: 'entered', state: 'implementing', round: 1, program: 'Some Agent' }]);
  return `${yw.url}/ui/kanban/items/${item}/runs/${RUN}`;
}

test('who writes to an agent finds a file of its tree under their texts and puts its path in, one step back away', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await saveText(yw.url, yw.adminToken, 'asks-first', 'Ask me first.');
  const window = await runOfAlice(yw, queued);
  const machine = await namingFiles(yw.url, yw.adminToken, ['crates/app/src/asks.rs', 'asks.md', 'docs/Звіт за грудень.md', 'web/<b>b.js', 'docs/a`tick.md']);
  machine.answers = false;
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(window);
  const field = page.getByLabel('Tell the agent something');
  await field.click();
  await page.keyboard.type('See @asks');
  await expect(names(page), 'the texts wait for no machine').toHaveText(['asks-first']);
  await expect(line(page)).toHaveText('Looking at the files on alice-laptop…');
  await expect(marked(page)).toContainText('asks-first');
  machine.answers = true;
  await expect(names(page)).toHaveText(['asks-first', 'asks.rs', 'asks.md']);
  await expect(options(page).locator('small')).toHaveText(['Ask me first.', 'crates/app/src', 'asks.md']);
  await expect(line(page)).toHaveText('Files on alice-laptop');
  await expect(marked(page)).toContainText('asks-first');

  await line(page).click();
  await expect(field, 'the line is nothing to take').toHaveValue('See @asks');
  await page.keyboard.press('ArrowUp');
  await expect(marked(page), 'the arrows go past the line').toContainText('asks.md');
  await page.keyboard.press('ArrowUp');
  await page.keyboard.press('Enter');
  await expect(field).toHaveValue('See `crates/app/src/asks.rs`');
  await expect(page.locator('.offer')).toHaveCount(0);
  await page.keyboard.press('ControlOrMeta+z');
  await expect(field).toHaveValue('See @asks');

  await field.fill('');
  for (const [typed, name, words] of [
    ['@звіт', 'Звіт за грудень.md', '`docs/Звіт за грудень.md`'],
    [' @b.js', '<b>b.js', '`web/<b>b.js`'],
    [' @tick', 'a`tick.md', '`` docs/a`tick.md ``'],
    [' `@asks.r', 'asks.rs', 'crates/app/src/asks.rs'],
  ]) {
    await page.keyboard.type(typed ?? '');
    await expect(names(page)).toHaveText([name ?? '']);
    const before = await field.inputValue();
    await page.keyboard.press('Tab');
    await expect(field).toHaveValue(`${before.slice(0, before.lastIndexOf('@'))}${words}`);
  }
  expect(machine.asked, 'one question for all of it').toEqual(['']);

  await tellChanges(yw.url, yw.adminToken, RUN, 'c0de'.repeat(10), [{ path: 'a.txt', kind: 'changed', added: 1, removed: 0, patch: { text: '@@ -1,1 +1,2 @@\n one\n+two\n' } }]);
  await page.goto(`${window}/changes`);
  await page.getByRole('button', { name: 'Remark on added line 2: two' }).click();
  await page.keyboard.type('As in @asks.r');
  await expect(names(page)).toHaveText(['asks.rs']);
  await machine.stop();
});

test('the description of an item and its comments are offered the files of a checkout that listens for its repository', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await writeNote(yw.url, yw.memberToken, queued, 'Half up?');
  const machine = await namingFiles(yw.url, yw.memberToken, ['src/billing/round.rs', 'README.md']);
  machine.answers = false;
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  const field = sheet.getByLabel('Write a comment');
  await field.click();
  await page.keyboard.type('@rou');
  await expect(line(page), 'a person without texts knows that files are on their way').toHaveText('Looking at the files on alice-laptop…');
  await expect(list(page)).toHaveCount(0);
  await expect(field).toHaveRole('textbox');
  await page.keyboard.press('Enter');
  await expect(field, 'the key is the field’s while there is nothing to take').toHaveValue('@rou\n');
  await expect(page.locator('.offer')).toHaveCount(0);
  await page.keyboard.type('@rou');
  await expect(line(page)).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.locator('.offer')).toHaveCount(0);
  await expect(sheet).toBeVisible();

  machine.answers = true;
  await page.keyboard.type(' @rou');
  await expect(names(page)).toHaveText(['round.rs']);
  await expect(field).toHaveRole('combobox');
  await options(page).click();
  await expect(field).toHaveValue('@rou\n@rou `src/billing/round.rs`');

  await part(sheet, 'Comments').locator('.msg').getByRole('button', { name: 'Edit' }).click();
  await page.keyboard.type(' @rou');
  await expect(names(page)).toHaveText(['round.rs']);
  await page.keyboard.press('Enter');
  await expect(sheet.getByLabel('Change the comment')).toHaveValue('Half up? `src/billing/round.rs`');

  await part(sheet, 'Description').getByRole('button', { name: 'Edit' }).click();
  const description = sheet.getByLabel('Description');
  await description.click();
  await page.keyboard.type('@rou');
  await expect(names(page)).toHaveText(['round.rs']);
  await page.keyboard.press('Enter');
  await expect(description).toHaveValue('`src/billing/round.rs`');
  await machine.stop();
});

test('without files the texts are there as ever, and the line says why there are none', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await saveText(yw.url, yw.memberToken, 'build', 'Run the build first.');
  await openItem(page, yw, queued);
  const field = windowOf(page, 'widgets#3').getByLabel('Write a comment');
  await field.click();
  await page.keyboard.type('@bui');
  await expect(names(page)).toHaveText(['build']);
  await expect(line(page)).toHaveText('No files: nothing listens on your machine. Run yw run listen there.');
  await page.keyboard.press('Enter');
  await expect(field).toHaveValue('Run the build first.');

  /** Has the page look anew. @param {string} words */
  const says = async (words) => {
    await page.reload();
    await field.fill('');
    await page.keyboard.type('@bui');
    await expect(names(page)).toHaveText(['build']);
    await expect(line(page)).toHaveText(words);
  };
  await hearAll(yw.url, yw.memberToken, THERE, STUDIO, { repository: 'web' });
  await says('No files: none of your machines listens for api.');
  await hearAll(yw.url, yw.memberToken, THERE, STUDIO, {});
  await says('No files: the yw on alice-studio is too old.');

  await page.route('**/ui/api/run-control', (route) => route.abort());
  await says('No files: the server could not be reached.');
  await page.unroute('**/ui/api/run-control');

  const machine = await namingFiles(yw.url, yw.memberToken, ['build.rs']);
  await page.route('**/ui/api/run-listeners/*/asks/*', (route) => route.fulfill({ status: 404, json: { error: { code: 'not_found', message: 'There is none.' } } }));
  await says('No files: alice-laptop did not answer.');
  await page.unroute('**/ui/api/run-listeners/*/asks/*');

  await page.keyboard.type(' for it');
  await page.keyboard.press('ControlOrMeta+Enter');
  await expect(windowOf(page, 'widgets#3').locator('.msg').filter({ hasText: '@bui for it' })).toBeVisible();
  await machine.stop();
});

test('a file beyond those a machine tells at once is found by three letters of its name', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  const machine = await namingFiles(yw.url, yw.memberToken, ['src/one.rs', 'src/other.rs', 'src/fees.rs']);
  machine.most = 2;
  await openItem(page, yw, queued);
  const field = windowOf(page, 'widgets#3').getByLabel('Write a comment');
  await field.click();
  await page.keyboard.type('@');
  await expect(names(page)).toHaveText(['one.rs', 'other.rs']);
  await expect(line(page)).toHaveText('Some of the files on alice-laptop. Type 3 letters to look among all of them.');
  await page.keyboard.type('fee');
  await expect(names(page)).toHaveText(['fees.rs']);
  await expect(line(page)).toHaveText('Files on alice-laptop');
  expect(machine.asked).toEqual(['', 'fee']);
  await machine.stop();
});

test('of two machines one names the files, and a new item that names no repository has none while they listen for two', async ({ page, yw }) => {
  await applySettings(yw.url, yw.adminToken, {
    ...widgetsSettings(),
    repos: [
      { id: 'api', remote: 'https://github.com/acme/widgets', areas: [{ name: 'billing', paths: ['src/billing/**'] }] },
      { id: 'web', remote: 'https://github.com/acme/web', areas: [{ name: 'cart', paths: ['src/cart/**'] }] },
    ],
  });
  await saveText(yw.url, yw.adminToken, 'fees', 'Mind the fees.');
  const studio = await namingFiles(yw.url, yw.adminToken, ['fees-of-studio.rs'], { checkout: THERE, machine: STUDIO });
  const laptop = await namingFiles(yw.url, yw.adminToken, ['fees-of-laptop.rs']);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban`);
  await page.getByRole('button', { name: 'New item' }).click();
  const form = page.getByRole('dialog', { name: 'New item' });
  const description = form.getByLabel('What has to be true');
  await description.click();
  await page.keyboard.type('@fees');
  await expect(names(page)).toHaveText(['fees', 'fees-of-laptop.rs']);
  await expect(line(page)).toHaveText('Files on alice-laptop');

  await studio.stop();
  const other = await namingFiles(yw.url, yw.adminToken, ['cart.js', 'fees.js'], { checkout: THERE, machine: STUDIO, repository: 'web' });
  await page.reload();
  await page.getByRole('button', { name: 'New item' }).click();
  await description.fill('');
  await page.keyboard.type('@fees');
  await expect(line(page)).toHaveText('No files: this item names no repository.');
  await expect(names(page)).toHaveText(['fees']);
  await form.getByLabel('Repository').selectOption('web');
  await description.click();
  await expect(names(page)).toHaveText(['fees', 'fees.js']);
  await expect(line(page)).toHaveText('Files on alice-studio');
  await Promise.all([other.stop(), laptop.stop()]);
});

test('a field that belongs to no repository has the texts alone and looks up no machine, beside one that has files', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await saveText(yw.url, yw.adminToken, 'build', 'Run the build first.');
  const machine = await namingFiles(yw.url, yw.adminToken, ['build.rs']);
  await askFromRun(yw.url, yw.adminToken, queued, RUN, 'What did you see?');
  await signIn(page, yw.url, yw.adminToken);
  let lookedUp = 0;
  page.on('request', (request) => {
    lookedUp += Number(request.url().endsWith('/ui/api/run-control'));
  });
  await page.goto(`${yw.url}/ui/questions`);
  await page.getByLabel('Your answer').click();
  await page.keyboard.type('@bui');
  await expect(page.getByRole('listbox', { name: 'Saved texts', exact: true }).getByRole('option')).toHaveCount(1);
  await expect(line(page)).toBeHidden();
  expect(lookedUp).toBe(0);

  await page.goto(`${yw.url}/ui/kanban/items/${queued}`);
  await windowOf(page, 'widgets#3').getByLabel('Write a comment').click();
  await page.keyboard.type('@bui');
  await expect(names(page)).toHaveText(['build', 'build.rs']);
  await machine.stop();
});

test('a list that waits for a machine when its page goes out of sight has it asked again once the page is back', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  const machine = await namingFiles(yw.url, yw.memberToken, ['src/billing/round.rs']);
  machine.answers = false;
  await openItem(page, yw, queued);
  await windowOf(page, 'widgets#3').getByLabel('Write a comment').click();
  await page.keyboard.type('@rou');
  await expect(line(page)).toHaveText('Looking at the files on alice-laptop…');
  /** @param {boolean} hidden */
  const turn = (hidden) => page.evaluate((value) => {
    Object.defineProperty(document, 'hidden', { value, configurable: true });
    document.dispatchEvent(new Event('visibilitychange'));
  }, hidden);
  await turn(true);
  // Longer than the page waits between two looks for the answer, so that it gave the question up.
  await page.evaluate(() => new Promise((resolve) => { setTimeout(resolve, 1200); }));
  machine.answers = true;
  await turn(false);
  await expect(names(page)).toHaveText(['round.rs']);
  await machine.stop();
});
