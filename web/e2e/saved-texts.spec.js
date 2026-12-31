// @ts-check
/**
 * The texts a person saved, put into what they write: `@` and the first letters of a name list them
 * under the field, by the keys and by the mouse, in a window, in a form over it and on a page the server
 * draws. A list that is put away takes nothing with it, and a server that does not answer takes nothing
 * from the writing. In the settings a person adds, changes, renames and deletes their texts, and what
 * they typed there outlasts a refusal and an answer that was lost.
 */

import { expect, test } from './fixtures.js';
import { holdBack } from './hold-back.js';
import { openItem, part, windowOf } from './item-window.js';
import { askFromRun, sendSteps, startRun, tellChanges } from './machine-api.js';
import { seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';
import { saveText } from './yw-api.js';

/** @typedef {import('@playwright/test').Page} Page */

const BUG = 'Steps:\n\nExpected:\nActual:';

/** @param {import('./server-process.js').RunningServer} yw @param {string} token */
async function saveBoth(yw, token) {
  await saveText(yw.url, token, 'bug-report', BUG);
  await saveText(yw.url, token, 'build', 'Run the build first.');
}

/** @param {Page} page */
const list = (page) => page.getByRole('listbox', { name: 'Saved texts' });

/** @param {Page} page */
const names = (page) => list(page).getByRole('option').locator('b');

/** The text of the list that is marked. @param {Page} page */
const marked = (page) => list(page).getByRole('option', { selected: true });

/** Has the page act as one that is shown again after another tab. @param {Page} page */
const showAgain = (page) => page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));

/** Puts the caret after everything in a field. @param {import('@playwright/test').Locator} field */
const goToEnd = (field) => field.evaluate((element) => {
  if (element instanceof HTMLTextAreaElement) {
    element.focus();
    element.setSelectionRange(element.value.length, element.value.length);
  }
});

test('a saved text takes the place of its name in a comment, and one step back brings the name again', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await saveBoth(yw, yw.memberToken);
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  const field = sheet.getByLabel('Write a comment');
  await field.click();
  await page.keyboard.type('See @bu');
  await expect(names(page)).toHaveText(['bug-report', 'build']);
  await expect(list(page).getByRole('option', { name: 'bug-report' })).toContainText('Steps:');
  await expect(field).toHaveRole('combobox');
  await expect(field).toHaveAttribute('aria-expanded', 'true');
  await expect(field).toHaveAttribute('aria-controls', await list(page).getAttribute('id') ?? '');
  const [first, second] = await list(page).getByRole('option').all();
  await expect(field).toHaveAttribute('aria-activedescendant', await first?.getAttribute('id') ?? '');
  await page.keyboard.press('ArrowDown');
  await expect(field).toHaveAttribute('aria-activedescendant', await second?.getAttribute('id') ?? '');
  await expect(marked(page)).toContainText('build');
  await page.keyboard.press('ArrowDown');

  await page.keyboard.press('Enter');
  await expect(list(page)).toHaveCount(0);
  await expect(field).toHaveValue(`See ${BUG}`);
  await expect(field).toHaveRole('textbox');
  await expect(field).not.toHaveAttribute('aria-controls');
  await page.keyboard.press('ControlOrMeta+z');
  await expect(field).toHaveValue('See @bu');
  // The step back leaves the name selected, and a selection calls nothing.
  await expect(list(page)).toHaveCount(0);
  await page.keyboard.press('ArrowRight');
  await expect(names(page)).toHaveCount(2);
  await page.keyboard.press('Tab');
  await expect(field).toHaveValue(`See ${BUG}`);
  await expect(field).toBeFocused();
  await page.keyboard.type(' Yes.');
  await page.reload();
  await expect(field, 'what a text put in is kept as what was typed').toHaveValue(`See ${BUG} Yes.`);

  await goToEnd(field);
  await page.keyboard.type(' @bui');
  await expect(names(page)).toHaveText(['build']);
  await page.keyboard.press('ControlOrMeta+Enter');
  await expect(part(sheet, 'Comments').locator('.msg').filter({ hasText: 'Actual: Yes. @bui' })).toBeVisible();
  await expect(list(page)).toHaveCount(0);
});

test('a name whose list was put away in one comment is offered in the next, and a key held too long takes a text once', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await saveBoth(yw, yw.memberToken);
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  const field = sheet.getByLabel('Write a comment');
  await field.click();
  await page.keyboard.type('@bu');
  await expect(names(page)).toHaveCount(2);
  await page.keyboard.press('Escape');
  await page.keyboard.press('ControlOrMeta+Enter');
  await expect(part(sheet, 'Comments').locator('.msg').filter({ hasText: '@bu' })).toBeVisible();
  await expect(field).toHaveValue('');
  await expect(field).toBeFocused();

  await page.keyboard.type('@bui');
  await expect(names(page)).toHaveText(['build']);
  await page.keyboard.down('Enter');
  await page.keyboard.down('Enter');
  await page.keyboard.down('Enter');
  await page.keyboard.up('Enter');
  await expect(field).toHaveValue('Run the build first.');
  await page.keyboard.press('Enter');
  await expect(field).toHaveValue('Run the build first.\n');
});

test('the marked text stays in sight where there is room for a few, and what was saved since joins a list that is open', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  for (const number of [1, 2, 3, 4, 5, 6, 7]) {
    await saveText(yw.url, yw.memberToken, `text-${number}`, 'Words');
  }
  await page.setViewportSize({ width: 1280, height: 420 });
  await openItem(page, yw, queued);
  await windowOf(page, 'widgets#3').getByLabel('Write a comment').click();
  await page.keyboard.type('@text');
  await expect(names(page)).toHaveCount(7);
  expect(await list(page).evaluate((box) => box.scrollHeight - box.clientHeight), 'there is no room for all').toBeGreaterThan(40);
  for (const number of [2, 3, 4, 5, 6]) {
    await page.keyboard.press('ArrowDown');
    await expect(marked(page)).toContainText(`text-${number}`);
  }
  await expect(marked(page)).toBeInViewport({ ratio: 0.9 });

  await page.keyboard.press('Escape');
  await saveText(yw.url, yw.memberToken, 'a-text', 'Words');
  await saveText(yw.url, yw.memberToken, 'text-0', 'Words');
  await showAgain(page);
  const release = await holdBack(page, '**/ui/api/texts');
  await page.keyboard.type(' @text');
  await expect(names(page), 'what is known is offered at once').toHaveCount(7);
  await page.keyboard.press('ArrowDown');
  release();
  await expect(names(page)).toHaveText(['text-0', 'text-1', 'text-2', 'text-3', 'text-4', 'text-5', 'text-6', 'text-7', 'a-text']);
  await expect(marked(page)).toContainText('text-2');
});

test('the list stays while an agent goes on beside the field, and a text that does not fit there is not cut', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  const run = 'r-0123456789ab';
  await saveText(yw.url, yw.adminToken, 'build', 'Run the build first.');
  await saveText(yw.url, yw.adminToken, 'long', 'w'.repeat(7995));
  const report = await startRun(yw.url, yw.adminToken, queued, 'alice-laptop', run);
  await report({ state: 'implementing' });
  const said = Array.from({ length: 40 }, (_, at) => ({ kind: 'said', text: { start: `Step number ${at + 2}.` } }));
  await sendSteps(yw.url, yw.adminToken, run, 1, [{ kind: 'entered', state: 'implementing', round: 1, program: 'Some Agent' }, ...said]);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${queued}/runs/${run}`);
  const steps = page.getByRole('region', { name: 'Steps' });
  await expect(steps.getByText('Step number 41.')).toBeInViewport();
  const field = page.getByLabel('Tell the agent something');
  await field.click();
  await page.keyboard.type('Then @bu');
  await expect(names(page)).toHaveText(['build']);
  await sendSteps(yw.url, yw.adminToken, run, 42, [{ kind: 'said', text: { start: 'Step number 42.' } }]);
  await expect(steps.getByText('Step number 42.')).toBeInViewport();
  await page.keyboard.press('Enter');
  await expect(field).toHaveValue('Then Run the build first.');

  await page.keyboard.type(' @lo');
  await expect(names(page)).toHaveText(['long']);
  await expect(marked(page)).toHaveAttribute('aria-disabled', 'true');
  await expect(marked(page)).toContainText('Too long for this field by 21 characters');
  await page.keyboard.press('Enter');
  await expect(field, 'nothing is put in').toHaveValue('Then Run the build first. @lo');
  await expect(names(page)).toHaveText(['long']);
});

test('Escape puts away the list alone, in a form over the board and in a remark on a line', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await saveBoth(yw, yw.adminToken);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban`);
  await page.getByRole('button', { name: 'New item' }).click();
  const form = page.getByRole('dialog', { name: 'New item' });
  const body = form.getByLabel('What has to be true');
  await body.click();
  await page.keyboard.type('@bu');
  await expect(names(page)).toHaveCount(2);
  await page.keyboard.down('Escape');
  await page.keyboard.down('Escape');
  await page.keyboard.up('Escape');
  await expect(list(page)).toHaveCount(0);
  await expect(form, 'a key that is held is pressed once').toBeVisible();
  await page.keyboard.type('g');
  await expect(body).toHaveValue('@bug');
  await expect(list(page), 'it was put away for this name').toHaveCount(0);
  await page.keyboard.type(' @bui');
  await expect(names(page)).toHaveText(['build']);
  await page.keyboard.press('Escape');
  await page.keyboard.press('Escape');
  await expect(form).toBeHidden();

  const run = 'r-0123456789ab';
  const report = await startRun(yw.url, yw.adminToken, queued, 'alice-laptop', run);
  await report({ state: 'implementing' });
  await sendSteps(yw.url, yw.adminToken, run, 1, [{ kind: 'entered', state: 'implementing', round: 1, program: 'Some Agent' }]);
  const patch = { text: '@@ -1,1 +1,2 @@\n one\n+two\n' };
  await tellChanges(yw.url, yw.adminToken, run, 'c0de'.repeat(10), [{ path: 'a.txt', kind: 'changed', added: 1, removed: 0, patch }]);
  await page.goto(`${yw.url}/ui/kanban/items/${queued}/runs/${run}/changes`);
  await page.getByRole('button', { name: 'Remark on added line 2: two' }).click();
  const remark = page.getByRole('textbox', { name: 'Remark on line 2' });
  await expect(remark).toBeFocused();
  await page.keyboard.type('@build');
  await expect(names(page)).toHaveText(['build']);
  await page.keyboard.press('Escape');
  await expect(list(page)).toHaveCount(0);
  await expect(remark).toHaveValue('@build');
  await expect(remark).toBeFocused();
});

test('a text is taken by the mouse on a page the server draws, and the focus stays in the field', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await saveBoth(yw, yw.adminToken);
  await askFromRun(yw.url, yw.adminToken, queued, 'r-first', 'What did you see?');
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/questions`);
  const answer = page.getByLabel('Your answer');
  await answer.click();
  await page.keyboard.type('(@');
  await expect(names(page)).toHaveText(['bug-report', 'build']);
  await list(page).getByRole('option', { name: 'build' }).click();
  await expect(answer).toHaveValue('(Run the build first.');
  await expect(answer).toBeFocused();
  await expect(list(page)).toHaveCount(0);

  await page.keyboard.type(' @');
  await expect(names(page)).toHaveCount(2);
  await page.getByRole('heading', { name: 'Questions' }).click();
  await expect(list(page), 'the list goes with the focus').toHaveCount(0);
});

test('writing goes on without the texts when the server does not answer, and a session that ended is told', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await saveBoth(yw, yw.memberToken);
  await openItem(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  const field = sheet.getByLabel('Write a comment');
  await page.route('**/ui/api/texts', (route) => route.abort());
  const failed = page.waitForEvent('requestfailed');
  await field.click();
  await page.keyboard.type('Ask @bu');
  await failed;
  await expect(list(page)).toHaveCount(0);
  await page.keyboard.press('ControlOrMeta+Enter');
  await expect(part(sheet, 'Comments').locator('.msg').filter({ hasText: 'Ask @bu' })).toBeVisible();

  await page.unroute('**/ui/api/texts');
  await field.click();
  await page.keyboard.type('@bu');
  await expect(names(page), 'the next name asks again').toHaveCount(2);
  await page.route('**/ui/api/texts', (route) => route.fulfill({ status: 401, json: { error: { code: 'unauthorized', message: 'Sign in.' } } }));
  await page.reload();
  await goToEnd(field);
  await page.keyboard.type(' @');
  await expect(page.getByRole('alert').filter({ hasText: 'Your session ended.' })).toBeVisible();
  await expect(field).toHaveValue('@bu @');
});

/** The part of the settings the texts are in. @param {Page} page */
const kept = (page) => page.getByRole('region', { name: 'Saved texts' });

/** @param {Page} page */
const keptNames = (page) => kept(page).getByRole('listitem').getByRole('heading');

test('a person adds, renames and deletes their texts in the settings, and a refusal takes nothing they typed', async ({ page, yw }) => {
  await signIn(page, yw.url, yw.memberToken);
  let reads = 0;
  page.on('request', (request) => {
    reads += Number(request.method() === 'GET' && request.url().endsWith('/ui/api/texts'));
  });
  await page.goto(`${yw.url}/ui/settings`);
  await expect(kept(page)).toContainText('You have none yet.');
  const add = kept(page).getByRole('button', { name: 'Add a text' });
  await add.click();
  const adding = kept(page).getByRole('form', { name: 'A new text' });
  await expect(adding.getByLabel('Name')).toBeFocused();
  await page.keyboard.type('Build');
  await adding.getByLabel('Words').fill('Run the build first.');
  await adding.getByRole('button', { name: 'Save' }).click();
  await expect(keptNames(page)).toHaveText(['build']);
  await expect(add).toBeFocused();

  await add.click();
  await page.keyboard.type('bug report');
  await adding.getByLabel('Words').fill(BUG);
  await adding.getByRole('button', { name: 'Save' }).click();
  await expect(adding.getByRole('alert')).toContainText('with no spaces');
  await expect(adding.getByRole('button', { name: 'Save' }), 'the focus comes back with the fields').toBeFocused();
  await expect(adding.getByLabel('Words')).toHaveValue(BUG);
  await adding.getByLabel('Name').fill('bug-report');
  await adding.getByRole('button', { name: 'Save' }).click();
  await expect(keptNames(page)).toHaveText(['bug-report', 'build']);

  await kept(page).getByRole('button', { name: 'Change bug-report' }).click();
  const changing = kept(page).getByRole('form', { name: 'Change bug-report' });
  await expect(changing.getByLabel('Words')).toHaveValue(BUG);
  await changing.getByLabel('Words').fill('');
  const before = reads;
  await changing.getByLabel('Words').pressSequentially('Ask @bui');
  await changing.getByLabel('Name').fill('build');
  await changing.getByRole('button', { name: 'Save' }).click();
  await expect(changing.getByRole('alert')).toContainText("You have a saved text 'build' already");
  await changing.getByLabel('Name').fill('ask');
  await changing.getByRole('button', { name: 'Save' }).click();
  await expect(keptNames(page)).toHaveText(['ask', 'build']);
  expect(reads, 'the words of a text call no other text').toBe(before + 1);
  await expect(kept(page).getByRole('listitem').first()).toContainText('Ask @bui');
  await expect(kept(page).getByRole('button', { name: 'Change ask' })).toBeFocused();

  await kept(page).getByRole('button', { name: 'Delete ask' }).click();
  const question = kept(page).getByRole('group', { name: 'Delete ask?' });
  await question.getByRole('button', { name: 'Cancel' }).click();
  await expect(kept(page).getByRole('button', { name: 'Delete ask' })).toBeFocused();
  await page.keyboard.press('Enter');
  await question.getByRole('button', { name: 'Delete', exact: true }).click();
  await expect(keptNames(page)).toHaveText(['build']);
  await page.reload();
  await expect(keptNames(page)).toHaveText(['build']);
});

test('a text whose answer was lost is saved once when it is saved again, and texts that could not be read are looked for again', async ({ page, yw }) => {
  await saveText(yw.url, yw.memberToken, 'bug', BUG);
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/settings`);
  await kept(page).getByRole('button', { name: 'Change bug' }).click();
  const changing = kept(page).getByRole('form', { name: 'Change bug' });
  await changing.getByLabel('Name').fill('defect');
  await page.route('**/ui/api/texts/defect', async (route) => {
    await route.fetch();
    await route.abort();
  }, { times: 1 });
  await changing.getByRole('button', { name: 'Save' }).click();
  await expect(changing.getByRole('alert')).toContainText('may or may not be saved');
  await expect(changing.getByLabel('Name')).toHaveValue('defect');
  await page.route('**/ui/api/texts', (route) => route.abort(), { times: 1 });
  await changing.getByRole('button', { name: 'Save' }).click();
  await expect(kept(page)).toContainText('could not be read');
  await kept(page).getByRole('button', { name: 'Look again' }).click();
  await expect(keptNames(page)).toHaveText(['defect']);
  await expect(kept(page)).not.toContainText('could not be read');
  await expect(kept(page).getByRole('button', { name: 'Add a text' })).toBeFocused();

  await kept(page).getByRole('button', { name: 'Delete defect' }).click();
  await page.route('**/ui/api/texts/defect', async (route) => {
    await route.fetch();
    await route.abort();
  }, { times: 1 });
  const question = kept(page).getByRole('group', { name: 'Delete defect?' });
  await question.getByRole('button', { name: 'Delete', exact: true }).click();
  await expect(question.getByRole('alert')).toContainText('may or may not be deleted');
  await showAgain(page);
  await expect(question).toHaveCount(0);
  await saveText(yw.url, yw.memberToken, 'defect', BUG);
  await showAgain(page);
  await expect(kept(page).getByRole('button', { name: 'Change defect' }), 'nobody asked to delete this one').toBeVisible();
});

test('while a text is being added, its form takes the focus of what is gone', async ({ page, yw }) => {
  await saveText(yw.url, yw.memberToken, 'bug', BUG);
  await signIn(page, yw.url, yw.memberToken);
  await page.route('**/ui/api/texts', (route) => route.abort(), { times: 1 });
  await page.goto(`${yw.url}/ui/settings`);
  await kept(page).getByRole('button', { name: 'Add a text' }).click();
  const name = kept(page).getByRole('form', { name: 'A new text' }).getByLabel('Name');
  await kept(page).getByRole('button', { name: 'Look again' }).click();
  await expect(keptNames(page)).toHaveText(['bug']);
  await expect(name).toBeFocused();

  await kept(page).getByRole('button', { name: 'Delete bug' }).click();
  await kept(page).getByRole('group', { name: 'Delete bug?' }).getByRole('button', { name: 'Delete', exact: true }).click();
  await expect(keptNames(page)).toHaveCount(0);
  await expect(name).toBeFocused();
});

test('a link to another part of the settings leads there, however many texts there are', async ({ page, yw }) => {
  for (const number of [1, 2, 3, 4, 5, 6, 7, 8, 9]) {
    await saveText(yw.url, yw.memberToken, `text-${number}`, BUG);
  }
  await signIn(page, yw.url, yw.memberToken);
  const release = await holdBack(page, '**/ui/api/texts');
  await page.addInitScript(() => {
    // As in a browser that keeps nothing in its place when something grows above it.
    const unanchored = new CSSStyleSheet();
    unanchored.replaceSync('* { overflow-anchor: none !important; }');
    document.addEventListener('DOMContentLoaded', () => {
      document.adoptedStyleSheets = [unanchored];
    });
  });
  await page.goto(`${yw.url}/ui/settings#settings-editor`);
  const editor = page.getByRole('heading', { name: 'Editor' });
  await expect(editor).toBeInViewport();
  release();
  await expect(keptNames(page)).toHaveCount(9);
  await expect(editor).toBeInViewport();
});

test('a page drawn for one member shows nothing of another who signed in since', async ({ page, yw }) => {
  await saveText(yw.url, yw.adminToken, 'only-alice', 'Hers alone.');
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/settings`);
  await expect(kept(page)).toContainText('You have none yet.');
  const beside = await page.context().newPage();
  await signIn(beside, yw.url, yw.adminToken);
  const answered = page.waitForResponse('**/ui/api/texts');
  await showAgain(page);
  await answered;
  await expect(page.getByRole('alert').filter({ hasText: 'Your session ended.' })).toBeVisible();
  await expect(keptNames(page)).toHaveCount(0);
});
