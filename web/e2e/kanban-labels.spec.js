// @ts-check
/**
 * The labels of a project on its board, in a real browser against the real server: a card and a row of
 * the list say which ones an item has, a person leaves on the board the cards with some of them, which
 * the address keeps, and picks those of an item in its window and in the form of a new one.
 */

import { expect, test } from './fixtures.js';
import { holdBack } from './hold-back.js';
import { openItem, windowOf } from './item-window.js';
import { TITLES, seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';
import { deleteLabel, labelItem, saveLabel } from './yw-api.js';

/** @typedef {import('@playwright/test').Page} Page */

/** The titles of the cards shown, in their order. @param {Page} page */
const cards = (page) => page.locator('[data-card]');

/** The labels the address asks for. @param {Page} page */
const label = (page) => new URL(page.url()).searchParams.get('label');

test('a person leaves the cards with a label on the board, and then those without any too', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban`);
  await expect(cards(page)).toHaveCount(3);
  await expect(page.getByRole('button', { name: 'Cards with: Any label' }), 'there is no label to choose').toHaveCount(0);

  for (const name of ['bug', 'docs', 'needs design', 'team/ui', 'ui']) {
    await saveLabel(yw.url, yw.memberToken, name, 'teal');
  }
  await labelItem(yw.url, yw.memberToken, seeded.queued, ['ui', 'docs', 'bug', 'team/ui', 'needs design']);
  await labelItem(yw.url, yw.memberToken, seeded.working, ['ui']);
  const queued = page.getByRole('link', { name: TITLES.queued });
  await expect(queued).toHaveAccessibleDescription(/Labels: ?bug ?docs ?needs design ?\+?2? and team\/ui, ui/);

  await page.getByRole('button', { name: 'Cards with: Any label' }).click();
  await page.getByRole('checkbox', { name: 'bug' }).check();
  await expect(cards(page)).toHaveText([TITLES.queued]);
  await page.getByRole('checkbox', { name: 'No label' }).check();
  await expect(cards(page)).toHaveText([TITLES.queued, TITLES.review]);
  expect(label(page)).toBe('bug,none');

  await page.goto(`${yw.url}/ui/kanban?view=list&label=bug,gone`);
  await expect(cards(page)).toHaveText([new RegExp(TITLES.queued)]);
  await expect(queued).toHaveAccessibleDescription(/Labels: ?bug ?docs ?needs design/);
  await page.getByRole('button', { name: 'Cards with: 2 labels' }).click();
  await page.getByRole('checkbox', { name: 'gone' }).click();
  await expect(page.getByRole('checkbox', { name: 'gone' }), 'the project has no such label').toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Cards with: bug' })).toBeFocused();
  expect(label(page)).toBe('bug');
});

/** The labels of a window or a form, by name. @param {import('@playwright/test').Locator} place @param {string} name */
const box = (place, name) => place.getByRole('checkbox', { name, exact: true });

test('labels are picked in the window of an item from the keyboard, each as it is pressed', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await saveLabel(yw.url, yw.memberToken, 'bug', 'red');
  await saveLabel(yw.url, yw.memberToken, 'ui', 'teal');
  await openItem(page, yw, seeded.working);
  const sheet = windowOf(page, 'widgets#1');
  const own = sheet.locator('.item-facts .lbl');

  await sheet.getByRole('button', { name: 'Add labels' }).press('Enter');
  const field = sheet.getByRole('textbox', { name: 'Find or name a label' });
  await page.keyboard.press('Tab');
  await expect(field).toBeFocused();

  // The first request is on its way until the second one is made.
  /** @type {() => void} */
  let answerFirst = () => {};
  const second = new Promise((resolve) => {
    answerFirst = () => resolve(undefined);
  });
  await page.route('**/ui/api/items/*', async (route) => {
    if (route.request().postData()?.includes('bug')) {
      await second;
    }
    await route.continue();
  });
  await field.pressSequentially('bu');
  await page.keyboard.press('Enter');
  await expect(box(sheet, 'bug')).toHaveAttribute('aria-disabled', 'true');
  await field.fill('ui');
  await page.keyboard.press('Enter');
  await expect(own.filter({ hasText: 'ui' }).first()).toBeVisible();
  answerFirst();
  await field.fill('Needs  design');
  await expect(sheet.getByRole('button', { name: 'Create “needs design”' })).toBeVisible();
  await page.keyboard.press('Enter');
  await expect(field, 'the next one can be named at once').toHaveValue('');
  await expect(field).toBeFocused();
  await expect(box(sheet, 'needs design')).toBeChecked();

  await page.keyboard.press('Escape');
  await expect(sheet.getByRole('button', { name: 'Change labels' })).toBeFocused();
  await expect(own).toHaveText(['bug', 'needs design', 'ui']);
  await page.keyboard.press('Enter');
  await expect(box(sheet, 'ui'), 'the last press is answered').not.toHaveAttribute('aria-disabled');
  await box(sheet, 'ui').press('Space');
  await expect(box(sheet, 'ui')).not.toBeChecked();
  await expect(box(sheet, 'ui')).toBeFocused();
  await page.keyboard.press('Escape');
  await sheet.getByText('History', { exact: true }).click();
  await expect(sheet.locator('.story li').first()).toContainText('Took the label ui off');
  await expect(sheet.locator('.story li').first()).toContainText('Labels: bug, needs design, ui → bug, needs design');
});

/** The field that finds a label or names a new one. @param {import('@playwright/test').Locator} place */
const finder = (place) => place.getByRole('textbox', { name: 'Find or name a label' });

/** Answers a request for a new label as a project does that has all it can have. @param {import('@playwright/test').Route} route */
const noRoom = (route) => route.fulfill({
  status: 409,
  json: { error: { code: 'labels_full', message: 'The project cannot have more labels.', details: {} } },
});

test('a label that is not made is said where its name was typed, and on the board once that is gone', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await openItem(page, yw, seeded.working);
  const sheet = windowOf(page, 'widgets#1');
  const refusal = sheet.getByRole('alert').filter({ hasText: 'The field' });
  await sheet.getByRole('button', { name: 'Add labels' }).click();
  await finder(sheet).fill('why?');
  await page.keyboard.press('Enter');
  await expect(refusal).toBeVisible();
  await finder(sheet).fill('why');
  await expect(refusal, 'nothing was asked about this name').toHaveCount(0);

  const answer = await holdBack(page, '**/ui/api/labels');
  await finder(sheet).fill('how?');
  await page.keyboard.press('Enter');
  await page.keyboard.press('Escape');
  await expect(finder(sheet)).toHaveCount(0);
  answer();
  await expect(page.getByRole('status').filter({ hasText: '“how?”' })).toContainText('The field');
  await sheet.getByRole('button', { name: 'Add labels' }).click();
  await finder(sheet).fill('how?');
  await expect(sheet.getByRole('button', { name: 'Create “how?”' })).toBeVisible();
  await expect(refusal, 'nothing was asked here yet').toHaveCount(0);
});

test('the Enter that ends the composing of a word makes no label, and one that is held makes no more', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await saveLabel(yw.url, yw.memberToken, 'bug', 'red');
  await openItem(page, yw, seeded.working);
  const sheet = windowOf(page, 'widgets#1');
  await sheet.getByRole('button', { name: 'Add labels' }).click();
  await finder(sheet).fill('bug');
  /** @type {string[]} */
  const sent = [];
  page.on('request', (request) => {
    if (request.method() !== 'GET') {
      sent.push(request.url());
    }
  });
  await finder(sheet).dispatchEvent('keydown', { key: 'Enter', isComposing: true, bubbles: true, cancelable: true });
  await finder(sheet).dispatchEvent('keydown', { key: 'Enter', repeat: true, bubbles: true, cancelable: true });
  await finder(sheet).press('Tab');
  await expect(box(sheet, 'bug')).toBeFocused();
  await expect(box(sheet, 'bug')).not.toBeChecked();
  expect(sent).toEqual([]);
});

test('a new item is created with the label that was named for it last', async ({ page, yw }) => {
  await seedWidgets(yw);
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/kanban`);
  await page.getByRole('button', { name: 'New item' }).click();
  const form = page.getByRole('dialog', { name: 'New item', exact: true });
  await form.getByLabel('Title').fill('Export orders');
  const answer = await holdBack(page, '**/ui/api/labels');
  await finder(form).fill('needs design');
  await page.keyboard.press('Enter');
  const create = form.getByRole('button', { name: 'Create', exact: true });
  await expect(create).toHaveAccessibleDescription('A label is being made…');
  await form.getByLabel('Title').press('Enter');
  await expect(form.getByLabel('Title'), 'the form is not on its way').toBeEnabled();
  await page.keyboard.press('Escape');
  await expect(form).toBeHidden();
  await page.getByRole('button', { name: 'New item' }).click();
  await expect(create, 'a form opened again goes on waiting').toHaveAccessibleDescription('A label is being made…');
  answer();
  await expect(create).not.toHaveAccessibleDescription('A label is being made…');
  await expect(box(form, 'needs design')).toBeChecked();
  await create.click();
  await expect(form).toBeHidden();
  await expect(page.getByRole('link', { name: 'Export orders' })).toHaveAccessibleDescription(/Labels: ?needs design/);
});

test('a label that was refused while the form was closed is not chosen once somebody else made it', async ({ page, yw }) => {
  await seedWidgets(yw);
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/kanban`);
  await page.getByRole('button', { name: 'New item' }).click();
  const form = page.getByRole('dialog', { name: 'New item', exact: true });
  await form.getByLabel('Title').fill('Export orders');
  const answer = await holdBack(page, '**/ui/api/labels', noRoom);
  await finder(form).fill('later');
  await page.keyboard.press('Enter');
  await page.keyboard.press('Escape');
  await expect(form).toBeHidden();
  answer();
  await expect(page.getByRole('status').filter({ hasText: '“later”' })).toContainText('cannot have more');
  const read = page.waitForResponse(async (told) => /\/ui\/api\/kanban(\?|$)/.test(told.url()) && (await told.text()).includes('"later"'));
  await saveLabel(yw.url, yw.adminToken, 'later', 'teal');
  await read;
  await page.getByRole('button', { name: 'New item' }).click();
  await expect(form.getByLabel('Title')).toHaveValue('Export orders');
  await expect(box(form, 'later')).toBeVisible();
  await expect(box(form, 'later'), 'nobody pressed it').not.toBeChecked();
  await page.reload();
  await page.getByRole('button', { name: 'New item' }).click();
  await expect(form.getByLabel('Title')).toHaveValue('Export orders');
  await expect(box(form, 'later'), 'a page that knows nothing of the refusal').not.toBeChecked();
  await form.getByRole('button', { name: 'Create', exact: true }).click();
  await expect(form).toBeHidden();
  await expect(page.getByRole('link', { name: 'Export orders' })).not.toHaveAccessibleDescription(/later/);
});

test('a form says why a label it waits for was not made, and does not choose it once somebody else made it', async ({ page, yw }) => {
  await seedWidgets(yw);
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/kanban`);
  const open = page.getByRole('button', { name: 'New item' });
  const form = page.getByRole('dialog', { name: 'New item', exact: true });
  const create = form.getByRole('button', { name: 'Create', exact: true });
  const refusal = form.getByRole('alert').filter({ hasText: 'cannot have more' });
  const answer = await holdBack(page, '**/ui/api/labels', noRoom);
  await open.click();
  await finder(form).fill('later');
  await page.keyboard.press('Enter');
  await finder(form).fill('needs design');
  await page.keyboard.press('Enter');
  await page.keyboard.press('Escape');
  await expect(form).toBeHidden();
  await open.click();
  await expect(create).toHaveAccessibleDescription('A label is being made…');
  answer();
  await expect(refusal).toContainText('“needs design”');
  await expect(refusal).toContainText('“later”');
  await expect(create).not.toHaveAccessibleDescription('A label is being made…');
  await expect(box(form, 'needs design')).toHaveCount(0);

  await saveLabel(yw.url, yw.adminToken, 'needs design', 'teal');
  await expect(box(form, 'needs design')).toBeVisible();
  await expect(box(form, 'needs design'), 'nobody pressed it').not.toBeChecked();
});

test('the form of a new item keeps the labels picked in it, and a copy starts with those of its item', async ({ page, yw }) => {
  await seedWidgets(yw);
  await saveLabel(yw.url, yw.memberToken, 'bug', 'red');
  await saveLabel(yw.url, yw.memberToken, 'ui', 'teal');
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/kanban`);
  const form = page.getByRole('dialog', { name: 'New item', exact: true });
  await page.getByRole('button', { name: 'New item' }).click();
  await form.getByLabel('Title').fill('Export orders');
  await form.getByRole('textbox', { name: 'Find or name a label' }).fill('bug');
  await page.keyboard.press('Enter');
  await form.getByRole('textbox', { name: 'Find or name a label' }).fill('');
  await box(form, 'ui').check();

  await page.reload();
  await page.getByRole('button', { name: 'New item' }).click();
  await expect(box(form, 'bug')).toBeChecked();
  await expect(box(form, 'ui'), 'the last one pressed is kept too').toBeChecked();

  await deleteLabel(yw.url, yw.memberToken, 'ui');
  await form.getByRole('button', { name: 'Create', exact: true }).click();
  await expect(form.getByRole('alert').filter({ hasText: 'ui' })).toBeVisible();
  await box(form, 'ui').click();
  await expect(box(form, 'ui'), 'the project has no such label').toHaveCount(0);
  await form.getByRole('button', { name: 'Create', exact: true }).click();
  await expect(form).toBeHidden();
  const card = page.getByRole('link', { name: 'Export orders' });
  await expect(card).toHaveAccessibleDescription(/Labels: ?bug/);

  await page.getByRole('article').filter({ hasText: 'Export orders' }).getByRole('button', { name: /^Actions for/ }).click();
  await page.getByRole('menuitem', { name: 'Duplicate it…' }).click();
  const copy = page.getByRole('dialog', { name: /^New item like/ });
  await expect(box(copy, 'bug')).toBeChecked();
});

test('a label goes to several cards at once, and the one that had it is named', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await saveLabel(yw.url, yw.memberToken, 'bug', 'red');
  await labelItem(yw.url, yw.memberToken, seeded.working, ['bug']);
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/kanban`);
  for (const title of [TITLES.working, TITLES.review]) {
    await page.getByRole('article').filter({ hasText: title }).getByRole('checkbox').click();
  }
  await page.getByRole('group', { name: 'Marked cards' }).getByRole('button', { name: 'Label…' }).click();
  const form = page.getByRole('dialog', { name: /^Add a label to/ });
  await form.getByLabel('Label').selectOption('bug');
  await form.getByLabel('Why').fill('Both lose money');
  await form.getByRole('button', { name: 'Add', exact: true }).click();
  await expect(form.getByRole('listitem').filter({ hasText: TITLES.working })).toContainText('It has bug already.');
  await expect(form.getByRole('status').filter({ hasText: '1 item has bug now. 1 item stays as it was.' })).toBeVisible();
  await expect(page.getByRole('article').filter({ hasText: TITLES.review }).locator('.lbl')).toHaveText('bug');
});
