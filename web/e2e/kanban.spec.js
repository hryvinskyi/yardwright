// @ts-check
/**
 * The board in a real browser, against the real server: an item written down on it stands in Ready;
 * a card dragged to Working is claimed once its form is sent, and one dragged inside Ready takes
 * its new place in the queue; the keys walk the cards and move one through its menu; a place a card
 * cannot go to says why and changes nothing; work goes to QA and comes back; a refusal of the
 * server is shown in the form, which keeps what was filled in; an item like an open one is created
 * once it is said how the two relate; what another member does shows without a reload; and the
 * window of an item opens over the board, takes a comment and an edit, and closes on Back and on
 * Escape with the focus on its card. An edit closed unsent undoes nothing of what somebody else
 * changed meanwhile; a comment being typed survives a change of the item and a read that fails; a
 * form is locked while its request is on its way, also when it is opened again, and says how it
 * ended; one that kept nothing of what was sent says that it waits; the question of a run is answered, never lifted; and nobody is offered to lift a hold of a
 * finished item. A managed run moves its card for every member, says there which step of its
 * pipeline it stands on, and tells its holder alone why it stopped. An item whose area is held for clean-up is claimed all the same, a held card
 * dragged to Ready lifts its hold, and a place in the queue that is gone is asked for again.
 * `Escape` and a press beside close only what lies on top, and a form says beforehand what goes to
 * the tracker. The same cards stand as a list, in groups, at an address of its own; the keys walk its
 * rows, and what another member does moves neither the focus nor what is folded.
 */

import { endSessions } from './end-session.js';
import { expect, test } from './fixtures.js';
import { holdBack } from './hold-back.js';
import { part } from './item-window.js';
import { askFromRun, startRun } from './machine-api.js';
import { expectSameDocument, markDocument } from './same-document.js';
import { TITLES, seedWidgets } from './seed.js';
import { pasteToken, signIn } from './sign-in.js';
import { applySettings, claimFrom, completeItem, foundFor, holdItem, importItems, widgetsSettings } from './yw-api.js';

/** @typedef {import('@playwright/test').Page} Page */

/**
 * A column of the board by its name.
 * @param {Page} page
 * @param {string} name
 */
const column = (page, name) => page.getByRole('region', { name });

/**
 * The card of an item, wherever it stands.
 * @param {Page} page
 * @param {string} title
 */
const card = (page, title) => page.getByRole('article').filter({ hasText: title });

/**
 * Makes the board and the items of a page answer as in a project that writes to a tracker, where the
 * items with a reference are published. Reaching a tracker takes a token of one, which a case has not.
 * @param {Page} page
 * @param {{ always: boolean, severities: string[] }} tracker
 */
async function withTracker(page, tracker) {
  await page.route('**/ui/api/kanban', async (route) => {
    const answer = await route.fetch();
    const body = await answer.json();
    await route.fulfill({ response: answer, json: { ...body, forms: { ...body.forms, tracker } } });
  });
  await page.route('**/ui/api/kanban/items/*', async (route) => {
    const answer = await route.fetch();
    const body = await answer.json();
    await route.fulfill({ response: answer, json: { ...body, page: { ...body.page, published: body.page.ticket } } });
  });
}

/**
 * Signs `token` in and opens the board, or an address of it, and waits for its cards.
 * @param {Page} page
 * @param {string} url the server's address
 * @param {string} token
 * @param {string} [path]
 */
async function openBoard(page, url, token, path = '/ui/kanban') {
  await signIn(page, url, token);
  await page.goto(`${url}${path}`);
  await expect(page.getByRole('article').first()).toBeAttached();
}

/**
 * Signs alice in and opens an address of the board as a list, and waits for its rows.
 * @param {Page} page
 * @param {import('./server-process.js').RunningServer} yw
 * @param {string} path
 */
async function openList(page, yw, path) {
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}${path}`);
  await expect(page.locator('[data-rows] [data-card]').first()).toBeVisible();
}

test('an item written down on the board stands in Ready, with the focus on its card', async ({ page, yw }) => {
  await seedWidgets(yw);
  await openBoard(page, yw.url, yw.memberToken);

  await page.keyboard.press('n');
  const form = page.getByRole('dialog', { name: 'New item' });
  await form.getByLabel('Title').fill('Export orders as CSV');
  await form.getByLabel('What has to be true when it is done').fill('A file with a row for each order.');
  await form.getByLabel('Priority').selectOption('1');
  await form.getByRole('button', { name: 'Create' }).click();

  await expect(form).toBeHidden();
  await expect(column(page, 'Ready')).toContainText('Export orders as CSV');
  await expect(page.getByRole('link', { name: 'Export orders as CSV' })).toBeFocused();
  await expect(page.getByRole('status').filter({ hasText: 'is created' })).toBeVisible();
});

test('the form of a new item asked for by its address opens once the board could be read', async ({ page, yw }) => {
  await seedWidgets(yw);
  await signIn(page, yw.url, yw.memberToken);
  await page.route('**/ui/api/kanban', (route) => route.abort());
  await page.goto(`${yw.url}/ui/kanban?new=1`);
  await expect(page).toHaveURL(`${yw.url}/ui/kanban`);
  const again = page.getByRole('button', { name: /again/i });
  await expect(again).toBeVisible();
  const form = page.getByRole('dialog', { name: 'New item', exact: true });
  await expect(form).toHaveCount(0);
  await page.unroute('**/ui/api/kanban');
  await again.click();
  await expect(form).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(form).toHaveCount(0);
  await page.reload();
  await expect(page.getByRole('link', { name: TITLES.working })).toBeVisible();
  await expect(form).toHaveCount(0);
});

test('a card dragged to Working is claimed once its form is sent', async ({ page, yw }) => {
  await seedWidgets(yw);
  await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#4', title: 'Export orders', areas_hint: ['api:search'] }]);
  await openBoard(page, yw.url, yw.memberToken);

  await card(page, 'Export orders').dragTo(column(page, 'Working'));
  const form = page.getByRole('dialog', { name: 'Claim widgets#4' });
  await expect(form.getByLabel('api:search')).toBeChecked();
  await expect(column(page, 'Ready'), 'dropping it changed nothing yet').toContainText('Export orders');
  await form.getByRole('button', { name: 'Claim', exact: true }).click();

  await expect(column(page, 'Working').getByRole('article').filter({ hasText: 'Export orders' })).toContainText('bob');
  await expect(column(page, 'Ready')).not.toContainText('Export orders');
  await expect(page.getByRole('link', { name: 'Export orders' })).toBeFocused();
});

test('an item whose area is held for clean-up is claimed and waits for it, and the next one cannot', async ({ page, yw }) => {
  await applySettings(yw.url, yw.adminToken, widgetsSettings());
  const [tidied = 0, exported = 0, printed = 0] = await importItems(yw.url, yw.adminToken, [
    { ref: 'gh:acme/widgets#4', title: 'Tidy the totals' },
    { ref: 'gh:acme/widgets#5', title: 'Export orders', areas_hint: ['api:billing'] },
    { ref: 'gh:acme/widgets#6', title: 'Print a packing slip' },
  ]);
  await claimFrom(yw.url, yw.adminToken, tidied, 'alice-laptop', { areas: ['api:billing'], kind: 'debt' });
  await openBoard(page, yw.url, yw.memberToken);
  await page.getByRole('button', { name: /^Waiting/ }).click();

  await column(page, 'Waiting').locator(`[data-card="${exported}"]`).dragTo(column(page, 'Working'));
  const form = page.getByRole('dialog', { name: 'Claim widgets#5' });
  await expect(form.getByLabel('api:billing')).toBeChecked();
  await expect(form).toContainText('your claim waits until they hand it over');
  await form.getByRole('button', { name: 'Claim', exact: true }).click();

  await expect(page.getByRole('status').filter({ hasText: 'It waits for api:billing from alice.' })).toBeVisible();
  await expect(column(page, 'Working')).toContainText('Export orders');

  await column(page, 'Ready').locator(`[data-card="${printed}"]`).dragTo(column(page, 'Working'));
  const next = page.getByRole('dialog', { name: 'Claim widgets#6' });
  await next.getByLabel('Add an area').selectOption('api:billing');
  await expect(next.getByLabel('api:billing')).toBeDisabled();
  await expect(next).toContainText('your claim for widgets#5 already waits for it');
});

test('a card dragged inside Ready takes its new place in the queue', async ({ page, yw }) => {
  await seedWidgets(yw);
  await importItems(yw.url, yw.adminToken, [
    { ref: 'gh:acme/widgets#4', title: 'Export orders', priority: 3 },
    { ref: 'gh:acme/widgets#5', title: 'Explain a failed payment', priority: 3 },
  ]);
  await openBoard(page, yw.url, yw.memberToken);
  const titles = column(page, 'Ready').locator('[data-card]');
  await expect(titles).toHaveText(['Export orders', 'Explain a failed payment']);

  await card(page, 'Explain a failed payment').dragTo(card(page, 'Export orders'), { targetPosition: { x: 40, y: 4 } });
  const form = page.getByRole('dialog', { name: 'Move widgets#5 in the queue' });
  await expect(form.getByLabel('Place').locator('option:checked')).toHaveText('Before widgets#4 Export orders');
  await form.getByLabel('Why').fill('Customers ask');
  await form.getByRole('button', { name: 'Move', exact: true }).click();

  await expect(titles).toHaveText(['Explain a failed payment', 'Export orders']);
});

test('the place chosen in the queue is asked for again when the item it names is not ready any more', async ({ page, yw }) => {
  await seedWidgets(yw);
  const [, explained = 0] = await importItems(yw.url, yw.adminToken, [
    { ref: 'gh:acme/widgets#4', title: 'Export orders', priority: 3 },
    { ref: 'gh:acme/widgets#5', title: 'Explain a failed payment', priority: 3 },
    { ref: 'gh:acme/widgets#6', title: 'Remember the filters', priority: 3 },
  ]);
  await openBoard(page, yw.url, yw.memberToken);

  await card(page, 'Remember the filters').dragTo(card(page, 'Explain a failed payment'), { targetPosition: { x: 40, y: 4 } });
  const form = page.getByRole('dialog', { name: 'Move widgets#6 in the queue' });
  await expect(form.getByLabel('Place').locator('option:checked')).toHaveText('Before widgets#5 Explain a failed payment');
  await form.getByLabel('Why').fill('Customers ask');
  await claimFrom(yw.url, yw.adminToken, explained, 'alice-laptop');
  await expect(column(page, 'Working')).toContainText('Explain a failed payment');

  await expect(form.getByLabel('Place')).toHaveValue('');
  await form.getByRole('button', { name: 'Move', exact: true }).click();
  await expect(form, 'nothing is sent before a place is chosen').toBeVisible();
  // By a key, as a person picks: `selectOption` leaves the page no time between `input` and `change`.
  await form.getByLabel('Place').press('F');
  await expect(form.getByLabel('Place')).toHaveValue('top');
  await form.getByRole('button', { name: 'Move', exact: true }).click();
  await expect(column(page, 'Ready').locator('[data-card]')).toHaveText(['Remember the filters', 'Export orders']);
});

test('a held card dragged from the shelf to Ready lifts its hold', async ({ page, yw }) => {
  await seedWidgets(yw);
  const [exported = 0] = await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#4', title: 'Export orders' }]);
  await openBoard(page, yw.url, yw.memberToken);
  await card(page, 'Export orders').dragTo(column(page, 'Waiting'));
  await page.getByRole('dialog', { name: 'Hold widgets#4' }).getByLabel('What it waits for').fill('Which columns?');
  await page.getByRole('button', { name: 'Hold', exact: true }).click();
  await page.getByRole('button', { name: /^Waiting/ }).click();
  await expect(column(page, 'Waiting').locator(`[data-card="${exported}"]`)).toBeVisible();

  await card(page, 'Export orders').dragTo(column(page, 'Ready'));
  const form = page.getByRole('dialog', { name: 'Lift the hold of widgets#4' });
  await expect(form).toContainText('Which columns?');
  await form.getByLabel('Why').fill('All of them');
  await form.getByRole('button', { name: 'Lift the hold' }).click();
  await expect(column(page, 'Ready')).toContainText('Export orders');
});

test('an open menu closes when another member moves its card, with the focus on the card', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await openBoard(page, yw.url, yw.adminToken);
  await card(page, TITLES.queued).getByRole('button', { name: 'Actions for widgets#3' }).click();
  await expect(page.getByRole('menu')).toBeVisible();

  await claimFrom(yw.url, yw.memberToken, seeded.queued, 'bob-desk');
  await expect(column(page, 'Working')).toContainText(TITLES.queued);
  await expect(page.getByRole('menu')).toHaveCount(0);
  await expect(page.getByRole('link', { name: TITLES.queued })).toBeFocused();
});

test('the keys walk the cards, and the menu of a card says why it cannot go somewhere', async ({ page, yw }) => {
  await seedWidgets(yw);
  await openBoard(page, yw.url, yw.adminToken);

  await page.keyboard.press('j');
  await expect(page.getByRole('link', { name: TITLES.queued })).toBeFocused();
  await page.keyboard.press('ArrowRight');
  await expect(page.getByRole('link', { name: TITLES.working })).toBeFocused();

  await page.keyboard.press('m');
  const menu = page.getByRole('menu', { name: 'Move widgets#1' });
  await expect(menu.getByRole('menuitem').first()).toBeFocused();
  await menu.getByRole('menuitem', { name: 'History' }).press('Enter');

  await expect(page.getByRole('alert').filter({ hasText: 'yw never merges for you' })).toBeVisible();
  await expect(column(page, 'Working')).toContainText(TITLES.working);
});

test('work goes to QA for a reason, and comes back', async ({ page, yw }) => {
  await seedWidgets(yw);
  await openBoard(page, yw.url, yw.memberToken);

  for (const { to, button } of [{ to: 'QA', button: 'Hand it over' }, { to: 'Working', button: 'Take it back' }]) {
    await card(page, TITLES.review).getByRole('button', { name: 'Actions for widgets#2' }).click();
    await page.getByRole('menuitem', { name: 'Move…' }).click();
    await page.getByRole('menuitem', { name: new RegExp(`^${to}`) }).click();
    const form = page.getByRole('dialog');
    await form.getByLabel('Why').fill('See the pull request');
    await form.getByRole('button', { name: button }).click();
    await expect(column(page, to)).toContainText(TITLES.review);
  }
});

test('a refusal of the server is shown in the form, which keeps what was filled in', async ({ page, yw }) => {
  await seedWidgets(yw);
  const [export_ = 0] = await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#4', title: 'Export orders' }]);
  await openBoard(page, yw.url, yw.memberToken);

  await card(page, 'Export orders').dragTo(column(page, 'Working'));
  const form = page.getByRole('dialog', { name: 'Claim widgets#4' });
  await form.getByLabel('Add an area').selectOption('api:search');
  await expect(form.getByLabel('api:search')).toBeChecked();
  await claimFrom(yw.url, yw.adminToken, export_, 'alice-laptop');
  await form.getByRole('button', { name: 'Claim', exact: true }).click();

  const refusal = form.getByRole('alert').filter({ hasText: 'alice claimed it a moment ago.' });
  await expect(refusal).toBeVisible();
  await expect(form.getByLabel('api:search')).toBeChecked();
  const send = form.getByRole('button', { name: 'Claim', exact: true });
  await expect(send).toBeFocused();

  const release = await holdBack(page, `**/ui/api/items/${export_}/claim`);
  await send.click();
  await expect(refusal).toHaveCount(0);
  await form.getByRole('heading').click();
  release();
  await expect(refusal).toBeVisible();
  await expect(send, 'a press on the form itself takes the focus nowhere else').toBeFocused();
});

test('a form sent after the session ended leads to signing in, and back to the board with what was typed', async ({ page, yw }) => {
  await seedWidgets(yw);
  await openBoard(page, yw.url, yw.memberToken);
  await page.getByRole('button', { name: 'New item' }).click();
  const form = page.getByRole('dialog', { name: 'New item' });
  await form.getByLabel('Title').fill('Weigh a parcel');
  endSessions(yw.database);
  await form.getByRole('button', { name: 'Create', exact: true }).click();
  await form.getByRole('alert').getByRole('link', { name: 'Sign in' }).click();
  await pasteToken(page, yw.memberToken);
  await expect(page).toHaveURL(`${yw.url}/ui/kanban`);
  await page.getByRole('button', { name: 'New item' }).click();
  await expect(form.getByLabel('Title')).toHaveValue('Weigh a parcel');
  await expect(form).toContainText('You typed this earlier. It is not created yet.');
  await form.getByLabel('Title').fill('Weigh each parcel');
  await expect(form, 'it is typed now').not.toContainText('You typed this earlier');
  await form.getByRole('button', { name: 'Create', exact: true }).click();
  await expect(form).toBeHidden();
  await page.getByRole('button', { name: 'New item' }).click();
  await expect(form.getByLabel('Title')).toHaveValue('');
  await expect(form).not.toContainText('You typed this earlier');
});

test('an item like an open one is created once it is said how the two relate', async ({ page, yw }) => {
  await seedWidgets(yw);
  await expect
    .poll(() => foundFor(yw.url, yw.adminToken, 'invoices customer'), { message: 'the item is not in the search index yet' })
    .toContain(TITLES.queued);
  await openBoard(page, yw.url, yw.adminToken);

  await page.getByRole('button', { name: 'New item' }).click();
  const form = page.getByRole('dialog', { name: 'New item' });
  await form.getByLabel('Title').fill(TITLES.queued);
  await form.getByRole('button', { name: 'Create' }).click();

  const told = form.getByRole('alert').filter({ hasText: 'Say how it relates to each' });
  await expect(told).toBeVisible();
  const relation = form.getByRole('group', { name: 'Already open' }).getByLabel(TITLES.queued);
  await relation.selectOption('Follows it up');
  await form.getByRole('button', { name: 'Close' }).click();
  await page.keyboard.press('n');
  await expect(form.getByLabel('Title')).toHaveValue(TITLES.queued);
  await expect(relation).toHaveValue('follow_up');
  await expect(told).toHaveCount(0);
  await form.getByRole('button', { name: 'Create' }).click();

  await expect(form).toBeHidden();
  await expect(card(page, TITLES.queued)).toHaveCount(2);

  await page.keyboard.press('n');
  await expect(form.getByLabel('Title')).toHaveValue('');
  await expect(relation).toHaveCount(0);
});

test('the window of a finished item still names its hold, and nobody is offered to lift it or to relate the item to others', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await holdItem(yw.url, yw.adminToken, seeded.review, 'Which refund rate counts?');
  await openBoard(page, yw.url, yw.memberToken, `/ui/kanban/items/${seeded.review}`);
  const window = page.getByRole('dialog', { name: 'Item widgets#2' });
  const hold = window.getByRole('listitem').filter({ hasText: 'Which refund rate counts?' });
  const relate = window.getByRole('button', { name: /^(Add a subtask|Make it part of|Say what it waits for|Link it)…$/ });
  await expect(hold.getByRole('button', { name: 'Lift…' })).toBeVisible();
  await expect(relate).toHaveCount(4);

  await completeItem(yw.url, yw.memberToken, seeded.review);
  await expect(hold.getByRole('button', { name: 'Lift…' })).toHaveCount(0);
  await expect(relate).toHaveCount(0);
  await expect(hold).toBeVisible();
});

test('what another member does shows on the board without a reload', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await openBoard(page, yw.url, yw.memberToken);
  await markDocument(page);

  await claimFrom(yw.url, yw.adminToken, seeded.queued, 'alice-laptop');

  await expect(column(page, 'Working')).toContainText(TITLES.queued);
  await expectSameDocument(page);
});

test('the window of an item opens over the board and closes with the focus on its card', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await openBoard(page, yw.url, yw.adminToken, '/ui/kanban?q=search');
  await markDocument(page);

  const link = page.getByRole('link', { name: TITLES.queued });
  await link.click();
  const window = page.getByRole('dialog', { name: 'Item widgets#3' });
  await expect(window.getByRole('heading', { name: TITLES.queued })).toBeFocused();
  await expect(page).toHaveURL(`${yw.url}/ui/kanban/items/${seeded.queued}?q=search`);

  await page.goBack();
  await expect(window).toBeHidden();
  await link.click();
  await expect(window.getByRole('heading', { name: TITLES.queued })).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(window).toBeHidden();
  await expect(page).toHaveURL(`${yw.url}/ui/kanban?q=search`);
  await expect(link).toBeFocused();
  await expectSameDocument(page);
});

test('Escape closes only what lies on top: a menu or a form over the window leaves it open', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await openBoard(page, yw.url, yw.adminToken, `/ui/kanban/items/${seeded.working}`);
  const window = page.getByRole('dialog', { name: 'Item widgets#1' });

  await window.getByRole('button', { name: 'Move…' }).click();
  await expect(page.getByRole('menu')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('menu')).toHaveCount(0);
  await expect(window.getByRole('button', { name: 'Move…' })).toBeFocused();

  await window.getByRole('button', { name: 'Move…' }).click();
  await page.getByRole('menu').getByText('Move widgets#1').click();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('menu')).toHaveCount(0);
  await expect(window).toBeVisible();

  await window.getByRole('button', { name: 'Release it…' }).click();
  const form = page.getByRole('dialog', { name: 'Release widgets#1' });
  await expect(form).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(form).toBeHidden();
  await expect(window).toBeVisible();
  expect(await window.evaluate((sheet) => sheet.contains(document.activeElement)), 'the focus stays in the window').toBe(true);
});

test('an open menu hears the keys after the board changed under it', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await openBoard(page, yw.url, yw.adminToken, `/ui/kanban/items/${seeded.queued}`);
  const window = page.getByRole('dialog', { name: 'Item widgets#3' });
  await window.getByRole('button', { name: 'Move…' }).click();
  await expect(page.getByRole('menuitem', { name: 'Ready, where it is' })).toBeFocused();
  await claimFrom(yw.url, yw.memberToken, seeded.queued, 'bob-laptop');
  await expect(page.getByRole('menuitem', { name: 'Working, where it is' })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('menu')).toHaveCount(0);
  await expect(window).toBeVisible();
});

test('a press beside an open menu closes it with any button of the mouse', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await openBoard(page, yw.url, yw.adminToken, `/ui/kanban/items/${seeded.working}`);
  const window = page.getByRole('dialog', { name: 'Item widgets#1' });
  const move = window.getByRole('button', { name: 'Move…' });

  for (const button of /** @type {const} */ (['right', 'middle'])) {
    await move.click();
    await expect(page.getByRole('menu')).toBeVisible();
    await page.mouse.move(5, 5);
    await page.mouse.down({ button });
    if (button === 'middle') {
      await page.mouse.up({ button });
    }
    await expect(page.getByRole('menu')).toHaveCount(0);
    await expect(move).toBeFocused();
    await expect(window).toBeVisible();
    if (button === 'right') {
      await page.mouse.up({ button });
    }
  }
});

test('a project without items, an item nobody knows and a session that ended each say so', async ({ page, yw }) => {
  await applySettings(yw.url, yw.adminToken, widgetsSettings());
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/kanban/items/999`);
  const window = page.getByRole('dialog', { name: 'Item #999' });
  await expect(window.getByRole('heading', { name: 'There is no item #999 here' })).toBeFocused();
  await window.getByRole('button', { name: 'Close' }).click();
  await expect(page.getByRole('heading', { name: 'This project has no open items' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Create an item' })).toBeVisible();

  const [exported = 0] = await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#4', title: 'Export orders' }]);
  await page.getByRole('link', { name: 'Export orders' }).click();
  const shown = page.getByRole('dialog', { name: 'Item widgets#4' });
  await expect(shown.getByRole('heading', { name: 'Export orders' })).toBeFocused();
  endSessions(yw.database);
  await claimFrom(yw.url, yw.adminToken, exported, 'alice-laptop');
  await expect(shown.getByRole('alert').filter({ hasText: 'Your session ended.' })).toBeVisible();
  await expect(shown.getByRole('link', { name: 'Sign in' })).toBeVisible();
});

test('signing in after the session ended leads back to the open window, and to the board once it is closed', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await signIn(page, yw.url, yw.memberToken);
  const item = `${yw.url}/ui/kanban/items/${seeded.queued}`;
  await page.goto(item);
  const shown = page.getByRole('dialog').filter({ hasText: TITLES.queued });
  await expect(shown).toBeVisible();
  endSessions(yw.database);
  await claimFrom(yw.url, yw.adminToken, seeded.queued, 'alice-laptop');
  await shown.getByRole('link', { name: 'Sign in' }).click();
  await pasteToken(page, yw.memberToken);
  await expect(page).toHaveURL(item);
  await expect(shown).toBeVisible();

  endSessions(yw.database);
  await holdItem(yw.url, yw.adminToken, seeded.queued, 'Wait for the new API');
  await expect(shown.getByRole('link', { name: 'Sign in' })).toBeVisible();
  await shown.getByRole('button', { name: 'Close' }).first().click();
  await page.getByRole('alert').filter({ hasText: 'Your session ended.' }).getByRole('link', { name: 'Sign in' }).click();
  await pasteToken(page, yw.memberToken);
  await expect(page).toHaveURL(`${yw.url}/ui/kanban`);
});

test('a public answer to the issue leaves the next comment in yw, and a tick outlives its closed window', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  /** @type {unknown[]} */
  const sent = [];
  await withTracker(page, { always: false, severities: ['S1'] });
  await page.route('**/ui/api/items/*/notes', async (route) => {
    const { publish, ...note } = route.request().postDataJSON();
    sent.push(publish);
    await route.continue({ postData: JSON.stringify(note) });
  });
  await openBoard(page, yw.url, yw.adminToken, `/ui/kanban/items/${seeded.queued}`);
  const window = page.getByRole('dialog', { name: 'Item widgets#3' });
  const field = window.getByLabel('Write a comment');
  const tick = window.getByLabel('Post it on the issue too');

  await field.fill('It ships on Friday.');
  await tick.check();
  await window.getByRole('button', { name: 'Close' }).click();
  await page.getByRole('link', { name: TITLES.queued }).click();
  await expect(field).toHaveValue('It ships on Friday.');
  await expect(tick).toBeChecked();
  await window.getByRole('button', { name: 'Comment', exact: true }).click();
  await expect(field).toHaveValue('');
  await expect(tick).not.toBeChecked();
  await field.fill('Friday is tight for us.');
  await window.getByRole('button', { name: 'Comment', exact: true }).click();
  await expect(field).toHaveValue('');
  expect(sent).toEqual([true, undefined]);
});

test('the form of a new item opened again while it is on its way is locked, and says there how it ended', async ({ page, yw }) => {
  await seedWidgets(yw);
  await openBoard(page, yw.url, yw.memberToken);
  const form = page.getByRole('dialog', { name: 'New item' });
  const create = form.getByRole('button', { name: 'Create' });
  const againWhileSending = async () => {
    await create.click();
    await form.getByRole('button', { name: 'Close' }).click();
    await page.keyboard.press('n');
    await expect(form.getByLabel('Title')).toHaveValue('Export orders as CSV');
    await expect(form.getByLabel('Title')).toBeDisabled();
    await expect(create).toBeDisabled();
  };

  const lose = await holdBack(page, '**/ui/api/items', (route) => route.abort());
  await page.keyboard.press('n');
  await form.getByLabel('Title').fill('Export orders as CSV');
  await againWhileSending();
  lose();
  await expect(form.getByRole('alert').filter({ hasText: 'nothing is created twice' })).toBeVisible();
  await expect(form.getByLabel('Title')).toBeEnabled();

  await page.unroute('**/ui/api/items');
  const answer = await holdBack(page, '**/ui/api/items');
  await againWhileSending();
  answer();
  await expect(form).toBeHidden();
  await expect(card(page, 'Export orders as CSV')).toHaveCount(1);
});

test('a form says when the project opens an issue by itself', async ({ page, yw }) => {
  await seedWidgets(yw);
  await withTracker(page, { always: false, severities: ['S1', 'S2'] });
  await openBoard(page, yw.url, yw.memberToken);

  await page.keyboard.press('n');
  const form = page.getByRole('dialog', { name: 'New item' });
  const tick = form.getByRole('checkbox', { name: /in the tracker/ });
  await form.getByLabel('Title').fill('Export orders as CSV');
  await expect(tick).not.toBeChecked();
  await form.getByLabel('Severity', { exact: true }).selectOption('S2');
  await expect(tick).toBeChecked();
  await expect(tick).toBeDisabled();
  await form.getByLabel('Severity', { exact: true }).selectOption('S3');
  await expect(tick).not.toBeChecked();
  await expect(tick).toBeEnabled();
  await tick.check();
  await form.getByRole('button', { name: 'Close' }).click();
  await page.keyboard.press('n');
  await expect(tick).toBeChecked();
});

test('the form of an item with an issue says that the issue keeps its text, and of one without says nothing', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await withTracker(page, { always: false, severities: ['S1'] });
  await openBoard(page, yw.url, yw.memberToken, `/ui/kanban/items/${seeded.queued}`);
  const window = page.getByRole('dialog', { name: 'Item widgets#3' });
  const edit = part(window, 'Description').getByRole('button', { name: 'Edit' });
  await edit.click();
  await expect(window.getByLabel('Description')).toHaveAccessibleDescription('The issue keeps its own title and text: yw does not change them.');

  await page.unroute('**/ui/api/kanban/items/*');
  await page.reload();
  await edit.click();
  await expect(window.getByLabel('Description')).toHaveAccessibleDescription('');
});

test('the window takes a comment and an edit, and shows both', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await openBoard(page, yw.url, yw.memberToken, `/ui/kanban/items/${seeded.queued}`);
  const window = page.getByRole('dialog', { name: 'Item widgets#3' });

  await window.getByLabel('Write a comment').fill('The customer number is in src/billing/round.rs');
  await window.getByRole('button', { name: 'Comment', exact: true }).click();
  await expect(window.getByText('The customer number is in')).toBeVisible();
  await expect(window.getByLabel('Write a comment')).toHaveValue('');

  const edit = part(window, 'Description').getByRole('button', { name: 'Edit' });
  await edit.click();
  await window.getByLabel('Title').fill('Search invoices by customer or number');
  await window.getByLabel('Why').fill('Support searches by number');
  await window.getByRole('button', { name: 'Save' }).click();
  await expect(window.getByRole('heading', { name: 'Search invoices by customer or number' })).toBeVisible();
  await expect(edit).toBeFocused();
  await window.getByText('History', { exact: true }).click();
  await expect(window.getByText('Support searches by number')).toBeVisible();
});

test('an edit closed unsent keeps what was typed and leaves the change of another alone', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const path = `/ui/kanban/items/${seeded.queued}`;
  await openBoard(page, yw.url, yw.adminToken, path);
  const window = page.getByRole('dialog', { name: 'Item widgets#3' });
  await window.getByRole('button', { name: 'Edit' }).click();
  await window.getByLabel('Description').fill('By number, too.');
  await window.getByRole('button', { name: 'Close' }).click();

  const renamed = await fetch(`${yw.url}/v1/items/${seeded.queued}`, {
    method: 'PATCH',
    headers: { authorization: `Bearer ${yw.memberToken}`, 'content-type': 'application/json' },
    body: JSON.stringify({ title: 'Find an invoice', reason: 'Shorter' }),
  });
  expect(renamed.status).toBe(200);

  await page.getByRole('link', { name: 'Find an invoice' }).click();
  await expect(window.getByLabel('Title')).toHaveValue('Find an invoice');
  await expect(window.getByLabel('Description')).toHaveValue('By number, too.');
  await window.getByLabel('Why').fill('Support asks');
  await window.getByRole('button', { name: 'Save' }).click();
  await expect(window.getByText('By number, too.')).toBeVisible();
  await expect(window.getByRole('heading', { name: 'Find an invoice' })).toBeVisible();
});

test('a comment being typed survives the change of another and a read that fails', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await openBoard(page, yw.url, yw.memberToken, `/ui/kanban/items/${seeded.queued}`);
  const window = page.getByRole('dialog', { name: 'Item widgets#3' });
  const field = window.getByLabel('Write a comment');

  await field.fill('First');
  await window.getByRole('button', { name: 'Comment', exact: true }).click();
  await expect(window.locator('.msg__body').filter({ hasText: 'First' })).toBeVisible();
  await expect(field).toHaveValue('');
  await expect(field).toBeFocused();
  await page.keyboard.type('Second, half');

  let failed = 0;
  await page.route('**/ui/api/kanban/items/*', async (route) => {
    failed += 1;
    await route.abort();
  });
  await field.focus();
  await claimFrom(yw.url, yw.adminToken, seeded.queued, 'alice-laptop');
  await expect.poll(() => failed).toBeGreaterThan(0);
  await expect(window.locator('.sheet__top')).toContainText('Working');
  await page.keyboard.type(' way');
  await expect(field).toHaveValue('Second, half way');

  const old = window.getByRole('alert').filter({ hasText: 'What you see may be old.' });
  await expect(old).toBeVisible();
  await page.unroute('**/ui/api/kanban/items/*');
  await old.getByRole('button', { name: 'Read it again' }).click();
  await expect(old).toBeHidden();
  await expect(field).toHaveValue('Second, half way');
});

test('a window opened again while a comment or an edit is on its way cannot send it twice, and leaves the focus where it is', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await openBoard(page, yw.url, yw.adminToken, `/ui/kanban/items/${seeded.queued}`);
  const window = page.getByRole('dialog', { name: 'Item widgets#3' });
  const again = async () => {
    await window.getByRole('button', { name: 'Close' }).click();
    await page.getByRole('link', { name: TITLES.queued }).click();
  };

  const field = window.getByLabel('Write a comment');
  const comment = window.getByRole('button', { name: 'Comment', exact: true });
  const answerNote = await holdBack(page, '**/ui/api/items/*/notes');
  await field.fill('It ships on Friday.');
  await comment.click();
  await again();
  await expect(field).toHaveValue('It ships on Friday.');
  await expect(field).toBeDisabled();
  await expect(comment).toBeDisabled();
  await window.getByRole('button', { name: 'Copy link' }).focus();
  answerNote();
  await expect(field).toHaveValue('');
  await expect(field).toBeEnabled();
  await expect(window.getByRole('button', { name: 'Copy link' })).toBeFocused();
  await expect(window.locator('.msg__body').filter({ hasText: 'It ships on Friday.' })).toHaveCount(1);

  const answerEdit = await holdBack(page, `**/ui/api/items/${seeded.queued}`);
  await part(window, 'Description').getByRole('button', { name: 'Edit' }).click();
  await window.getByLabel('Description').fill('By number, too.');
  await window.getByLabel('Why').fill('Support asks');
  await window.getByRole('button', { name: 'Save' }).click();
  await again();
  await expect(window.getByLabel('Description')).toHaveValue('By number, too.');
  await expect(window.getByLabel('Description')).toBeDisabled();
  await expect(window.getByRole('button', { name: 'Save' })).toBeDisabled();
  await field.fill('Thanks');
  answerEdit();
  await expect(window.getByRole('button', { name: 'Save' })).toBeHidden();
  await expect(window.locator('.prose')).toHaveText('By number, too.');
  await expect(field).toBeFocused();
});

test('an edit cancelled and opened again while it is on its way says so in place of the old text, and closes once it is made', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await openBoard(page, yw.url, yw.adminToken, `/ui/kanban/items/${seeded.queued}`);
  const window = page.getByRole('dialog', { name: 'Item widgets#3' });
  const answer = await holdBack(page, `**/ui/api/items/${seeded.queued}`);
  await window.getByRole('button', { name: 'Edit' }).click();
  await window.getByLabel('Description').fill('By number, too.');
  await window.getByLabel('Why').fill('Support asks');
  await window.getByRole('button', { name: 'Save' }).click();
  await window.getByRole('button', { name: 'Cancel' }).click();
  await window.getByRole('button', { name: 'Edit' }).click();

  await expect(window.getByText('A request like this is on its way already.')).toBeVisible();
  await expect(window.getByLabel('Description')).toHaveCount(0);
  await expect(window.getByRole('button', { name: 'Save' })).toBeDisabled();
  await expect(window.getByRole('button', { name: 'Cancel' })).toBeFocused();
  answer();
  await expect(window.locator('.prose')).toHaveText('By number, too.');
  await expect(window.getByRole('button', { name: 'Edit' })).toBeFocused();
});

test('a refusal that comes after its form was closed is still told', async ({ page, yw }) => {
  await seedWidgets(yw);
  const [export_ = 0] = await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#4', title: 'Export orders' }]);
  await openBoard(page, yw.url, yw.memberToken);
  await page.route('**/ui/api/items/*/claim', async (route) => {
    await claimFrom(yw.url, yw.adminToken, export_, 'alice-laptop');
    await expect(page.getByRole('dialog')).toBeHidden();
    await route.continue();
  });

  await card(page, 'Export orders').dragTo(column(page, 'Working'));
  await page.getByRole('dialog').getByRole('button', { name: 'Claim', exact: true }).click();
  await page.keyboard.press('Escape');

  await expect(page.getByRole('status').filter({ hasText: 'widgets#4: alice claimed it a moment ago.' })).toBeVisible();
});

test('a short form opened again while its request is on its way says so, and then how it ended', async ({ page, yw }) => {
  await seedWidgets(yw);
  const [export_ = 0] = await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#4', title: 'Export orders' }]);
  await openBoard(page, yw.url, yw.memberToken);
  const answer = await holdBack(page, '**/ui/api/items/*/claim', async (route) => {
    await claimFrom(yw.url, yw.adminToken, export_, 'alice-laptop');
    await route.continue();
  });

  const form = page.getByRole('dialog', { name: 'Claim widgets#4' });
  await card(page, 'Export orders').dragTo(column(page, 'Working'));
  await form.getByLabel('Add an area').selectOption('api:search');
  await form.getByRole('button', { name: 'Claim', exact: true }).click();
  await page.keyboard.press('Escape');
  await card(page, 'Export orders').dragTo(column(page, 'Working'));

  await expect(form.getByText('A request like this is on its way already.')).toBeVisible();
  await expect(form.getByLabel('Add an area')).toHaveCount(0);
  await expect(form.getByRole('button', { name: 'Claim', exact: true })).toBeDisabled();
  answer();
  await expect(form.getByRole('alert')).toContainText('alice claimed it a moment ago.');
  await page.unroute('**/ui/api/items/*/claim');
  await form.getByLabel('Add an area').selectOption('api:search');
  await form.getByRole('button', { name: 'Claim', exact: true }).click();
  await expect(form.getByRole('button', { name: 'Claim', exact: true })).toBeFocused();
  await expect(form.getByLabel('api:search')).toBeChecked();
});

test('the question of a run is answered, and nobody is offered to lift it', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await askFromRun(yw.url, yw.adminToken, seeded.working, 'r-first', 'Which rate applies?');
  await openBoard(page, yw.url, yw.adminToken, `/ui/kanban/items/${seeded.working}`);
  const window = page.getByRole('dialog', { name: 'Item widgets#1' });
  const waits = window.locator('.rowlist li').filter({ hasText: 'r-first' });

  await expect(waits.getByRole('link', { name: 'Answer it' })).toBeVisible();
  await expect(waits.getByRole('button')).toHaveCount(0);
});

test('a run moves its card for every member, and why it stopped is told to its holder alone', async ({ page, browser, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', 'r-0123456789ab');
  const context = await browser.newContext();
  const teammate = await context.newPage();
  const tabs = [page, teammate];
  await openBoard(page, yw.url, yw.adminToken);
  await openBoard(teammate, yw.url, yw.memberToken);
  await Promise.all(tabs.map(markDocument));

  await report({ state: 'checking' });
  for (const tab of tabs) {
    await expect(column(tab, 'Checks')).toContainText(TITLES.queued);
  }

  const pipeline = { name: 'bug', step: 'reproduce', number: 1, of: 5 };
  const back = { state: 'implementing', round: 2, checks: { passed: 4, total: 5 }, pipeline };
  await report(back);
  for (const tab of tabs) {
    const working = column(tab, 'Working').getByRole('article').filter({ hasText: TITLES.queued });
    await expect(working).toContainText('Round 2 · 4 of 5 checks passed');
    await expect(working).toContainText('reproduce, 1 of 5');
  }

  await report({ ...back, held_up: true, reason: 'The disk is full' });
  for (const tab of tabs) {
    await column(tab, 'Needs you').getByRole('link', { name: TITLES.queued }).click();
    await expect(tab.getByRole('dialog')).toContainText('Held up by the machine');
    await expectSameDocument(tab);
  }
  await expect(page.getByRole('dialog')).toContainText('The disk is full');
  await expect(page.getByRole('dialog')).toContainText('yw run resume r-0123456789ab');
  await expect(teammate.getByRole('dialog')).not.toContainText('The disk is full');
  await expect(teammate.getByRole('dialog')).not.toContainText('yw run resume');
  await context.close();
});

test.describe('with a finger', () => {
  test.use({ hasTouch: true, viewport: { width: 1366, height: 1024 } });

  /**
   * Taps where `target` lies, though something covers it.
   * @param {Page} page
   * @param {import('@playwright/test').Locator} target
   */
  async function tapOver(page, target) {
    const { x, y, height } = await target.boundingBox() ?? { x: 0, y: 0, height: 0 };
    await page.touchscreen.tap(x + 20, y + height / 2);
  }

  test('a tap beside an open menu closes the menu alone and gives its button the focus', async ({ page, yw }) => {
    const seeded = await seedWidgets(yw);
    await openBoard(page, yw.url, yw.adminToken);
    const menu = page.getByRole('menu');

    await page.getByRole('button', { name: 'Actions for widgets#1' }).tap();
    await expect(menu).toBeVisible();
    await tapOver(page, page.getByRole('link', { name: TITLES.review }));
    await expect(menu).toHaveCount(0);
    await expect(page.getByRole('dialog')).toHaveCount(0);
    await expect(page.getByRole('button', { name: 'Actions for widgets#1' })).toBeFocused();

    await page.goto(`${yw.url}/ui/kanban/items/${seeded.working}`);
    const window = page.getByRole('dialog', { name: 'Item widgets#1' });
    await window.getByRole('button', { name: 'Move…' }).tap();
    await expect(menu).toBeVisible();
    await tapOver(page, page.locator('.nav').getByText('Queue'));
    await expect(menu).toHaveCount(0);
    await expect(window).toBeVisible();
    await expect(window.getByRole('button', { name: 'Move…' })).toBeFocused();
  });

  test('a tap beside a form or a window closes it and opens nothing under the finger', async ({ page, yw }) => {
    const seeded = await seedWidgets(yw);
    await openBoard(page, yw.url, yw.adminToken);

    await page.getByRole('button', { name: 'New item' }).tap();
    await expect(page.getByRole('dialog', { name: 'New item' })).toBeVisible();
    await tapOver(page, page.locator('.card').filter({ hasText: TITLES.queued }));
    await expect(page.getByRole('dialog')).toHaveCount(0);
    await expect(page).toHaveURL(`${yw.url}/ui/kanban`);

    await page.goto(`${yw.url}/ui/kanban/items/${seeded.working}`);
    await expect(page.getByRole('dialog', { name: 'Item widgets#1' })).toBeVisible();
    await tapOver(page, page.locator('.nav').getByText('Queue'));
    await expect(page.getByRole('dialog')).toHaveCount(0);
    await expect(page).toHaveURL(`${yw.url}/ui/kanban`);
  });
});

/**
 * A group of the list by its name.
 * @param {Page} page
 * @param {string} name
 */
const group = (page, name) => page.getByRole('region', { name, exact: true });

test('the list shows the filtered cards of the board, opens again by its address, and goes back to the board', async ({ page, yw }) => {
  await seedWidgets(yw);
  await openBoard(page, yw.url, yw.adminToken, '/ui/kanban?q=invoice');
  await markDocument(page);
  const view = page.getByRole('navigation', { name: 'View' });

  await view.getByRole('link', { name: 'List' }).click();
  await expect(view.getByRole('link', { name: 'List' })).toHaveAttribute('aria-current', 'true');
  await expect(group(page, 'Ready').getByRole('link', { name: `widgets#3 ${TITLES.queued}` })).toBeVisible();
  await expect(group(page, 'Working')).toContainText(TITLES.working);
  await expect(page.getByText(TITLES.review)).toHaveCount(0);
  await page.getByLabel('Group the rows').selectOption('Group by area');
  await expect(group(page, 'api:billing').locator('[data-card]')).toHaveCount(2);
  const address = page.url();

  await page.goBack();
  await expect(view.getByRole('link', { name: 'Board' })).toHaveAttribute('aria-current', 'true');
  await expect(column(page, 'Ready')).toContainText(TITLES.queued);
  await expect(card(page, TITLES.review), 'the filter stayed').toHaveCount(0);
  await expectSameDocument(page);

  await page.goto(address);
  await expect(group(page, 'api:billing').locator('[data-card]')).toHaveCount(2);
  await expect(page.getByRole('searchbox', { name: 'Find a card' })).toHaveValue('invoice');
});

test('the keys walk the rows, also those of one item, and its window closes onto the row it was opened from', async ({ page, yw }) => {
  await applySettings(yw.url, yw.adminToken, widgetsSettings());
  const [exported = 0, printed = 0] = await importItems(yw.url, yw.adminToken, [
    { ref: 'gh:acme/widgets#4', title: 'Export orders', areas_hint: ['api:billing', 'api:search'] },
    { ref: 'gh:acme/widgets#5', title: 'Print a packing slip', areas_hint: ['api:billing'] },
  ]);
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/kanban?view=list&group=area`);
  const row = (/** @type {string} */ area, /** @type {number} */ item) => group(page, area).locator(`[data-card="${item}"]`);
  await expect(row('api:search', exported)).toBeVisible();

  await page.keyboard.press('j');
  await expect(row('api:billing', exported)).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(row('api:billing', printed)).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(row('api:search', exported)).toBeFocused();

  await page.keyboard.press('Enter');
  const window = page.getByRole('dialog', { name: 'Item widgets#4' });
  await expect(window.getByRole('heading', { name: 'Export orders' })).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(window).toBeHidden();
  await expect(row('api:search', exported)).toBeFocused();

  await page.keyboard.press('m');
  await expect(page.getByRole('menu', { name: 'Move widgets#4' })).toHaveCount(1);
  await page.getByRole('menuitem', { name: 'Working' }).click();
  await expect(page.getByRole('dialog', { name: 'Claim widgets#4' })).toBeVisible();
});

test('a window closes onto the new row of its item when the item changed its group meanwhile', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await openList(page, yw, '/ui/kanban?view=list');
  const row = (/** @type {string} */ column) => group(page, column).locator(`[data-card="${seeded.queued}"]`);
  await row('Ready').focus();
  await page.keyboard.press('Enter');
  const window = page.getByRole('dialog', { name: 'Item widgets#3' });
  await expect(window).toBeVisible();

  await claimFrom(yw.url, yw.memberToken, seeded.queued, 'bob-desk');
  await expect(row('Working')).toHaveCount(1);
  await page.keyboard.press('Escape');
  await expect(window).toBeHidden();
  await expect(row('Working')).toBeFocused();
});

test('what another member does leaves a folded group folded and the focus with the row', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await openList(page, yw, '/ui/kanban?view=list');
  const working = page.getByRole('button', { name: /^Working/ });
  await working.click();
  await expect(working).toHaveAttribute('aria-expanded', 'false');
  await group(page, 'Ready').locator(`[data-card="${seeded.queued}"]`).focus();

  await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#4', title: 'Export orders', priority: 0 }]);
  await expect(group(page, 'Ready')).toContainText('Export orders');
  await expect(group(page, 'Ready').locator(`[data-card="${seeded.queued}"]`)).toBeFocused();

  await claimFrom(yw.url, yw.memberToken, seeded.queued, 'bob-desk');
  await expect(working).toContainText('2');
  await expect(working).toHaveAttribute('aria-expanded', 'false');
  await expect(page.getByRole('heading', { name: 'Kanban' }), 'its row is in the folded group').toBeFocused();
});

test('a list the filters leave empty says so and clears them, and keeps its groups', async ({ page, yw }) => {
  await seedWidgets(yw);
  await openList(page, yw, '/ui/kanban?view=list&group=priority');
  const priorities = page.getByRole('group', { name: 'Priority' });
  await priorities.getByRole('button', { name: 'P2' }).click();
  await expect(page.locator('[data-card]')).toHaveCount(1);
  await priorities.getByRole('button', { name: 'P1' }).click();
  await expect(page.locator('[data-card]')).toHaveCount(3);
  await page.getByRole('button', { name: 'Cards of: Anyone' }).click();
  await page.getByRole('checkbox', { name: 'Nobody' }).check();
  await expect(page.locator('[data-card]')).toHaveCount(1);

  await page.getByRole('searchbox', { name: 'Find a card' }).fill('nothing like it');
  await expect(page.getByText('No card matches the filters.')).toBeVisible();
  await page.getByRole('button', { name: 'Clear filters', exact: true }).click();
  await expect(page.locator('[data-card]')).toHaveCount(3);
  await expect(group(page, 'Priority 1').locator('[data-card]')).toHaveCount(2);
});

test('on a phone the list reads without scrolling sideways', async ({ page, yw }) => {
  await seedWidgets(yw);
  await page.setViewportSize({ width: 390, height: 844 });
  await openList(page, yw, '/ui/kanban?view=list');
  expect(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)).toBe(false);
});

test('on a phone the board shows one column at a time and does not scroll sideways', async ({ page, yw }) => {
  await seedWidgets(yw);
  await page.setViewportSize({ width: 400, height: 860 });
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban`);

  await expect(card(page, TITLES.queued)).toBeVisible();
  await expect(card(page, TITLES.working)).toBeHidden();
  await page.getByLabel('Column').selectOption({ label: 'Working · 1' });
  await expect(card(page, TITLES.working)).toBeVisible();
  await expect(card(page, TITLES.queued)).toBeHidden();
  expect(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)).toBe(false);
});
