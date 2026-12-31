// @ts-check
/**
 * The list of the managed runs, in a real browser against the real server: whoever ran them finds what
 * turned to them while they were away, by name, state or words, and puts away what is over. The name of a
 * run is everybody's; what its member keeps of it beside that is told to nobody else.
 */

import { endSessions } from './end-session.js';
import { expect, test } from './fixtures.js';
import { openItem, part, windowOf } from './item-window.js';
import { listenForRuns, runOn, startRun } from './machine-api.js';
import { moveProjects } from './move-project.js';
import { TITLES, seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';
import { CHECKOUTS, claimItem, importItems, openSession } from './yw-api.js';

/** @typedef {import('@playwright/test').Page} Page */
/** @typedef {import('./server-process.js').RunningServer} RunningServer */

const ASKS = 'r-00000000000a';
const WORKS = 'r-00000000000b';
const MERGED = 'r-00000000000c';
const THEIRS = 'r-00000000000d';

const EXPORT = 'Export orders';
const EXPLAIN = 'Explain a failed payment';
const PRINT = 'Print a packing slip';

/**
 * Three runs of bob's — one that asks him something, one at work and one merged — and one of alice's.
 * @param {RunningServer} yw
 */
async function seedRuns(yw) {
  const { queued } = await seedWidgets(yw);
  const [asks = 0, works = 0, merged = 0] = await importItems(yw.url, yw.adminToken, [
    { ref: 'gh:acme/widgets#4', title: EXPORT },
    { ref: 'gh:acme/widgets#5', title: EXPLAIN },
    { ref: 'gh:acme/widgets#6', title: PRINT },
  ]);
  const theirs = await startRun(yw.url, yw.adminToken, queued, 'alice-laptop', THEIRS);
  await theirs({ state: 'implementing' });
  const last = await startRun(yw.url, yw.memberToken, merged, 'bob-desk', MERGED);
  await last({ state: 'merged' });
  const second = await startRun(yw.url, yw.memberToken, works, 'bob-desk', WORKS);
  await second({ state: 'implementing', round: 2, checks: { passed: 4, total: 5 } });
  const first = await startRun(yw.url, yw.memberToken, asks, 'bob-desk', ASKS);
  await first({ state: 'waiting_for_answer' });
  return { asks, works, merged, first, second };
}

/** @param {Page} page @param {RunningServer} yw @param {string} [query] @param {string} [token] */
async function openRuns(page, yw, query = '', token = yw.memberToken) {
  await signIn(page, yw.url, token);
  await page.goto(`${yw.url}/ui/agents?view=runs${query}`);
  await expect(page.getByRole('link', { name: /^Runs/, exact: true })).toHaveAttribute('aria-current', 'true');
}

/** @param {Page} page */
const rows = (page) => page.getByRole('list', { name: 'Runs' }).getByRole('listitem');

/** The titles of the rows, in their order. @param {Page} page */
const titles = (page) => rows(page).locator('.row__t');

/** @param {Page} page @param {string} title */
const row = (page, title) => rows(page).filter({ has: page.locator('.row__t', { hasText: title }) });

/** @param {Page} page */
const said = (page) => page.locator('.agents-page .toast-region');

/** Picks an entry of the menu of a run. @param {Page} page @param {string} title @param {string} entry */
async function pick(page, title, entry) {
  await page.getByRole('button', { name: `Actions for ${title}` }).click();
  await page.getByRole('menuitem', { name: entry, exact: true }).click();
}

test('what turned to a member while they were away is new until they look at it', async ({ page, yw }) => {
  const { first } = await seedRuns(yw);
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/agents`);
  await page.getByRole('link', { name: 'Runs · 2 new' }).click();
  await expect(page).toHaveURL(/\/ui\/agents\?view=runs$/);
  await page.goBack();
  await expect(page.getByRole('list', { name: 'Agents' }), 'the browser goes back to the office').toBeVisible();
  await page.goForward();
  await expect(titles(page)).toHaveText([EXPORT, EXPLAIN, PRINT]);
  await expect(row(page, EXPORT)).toContainText('New');
  await expect(row(page, EXPORT)).toContainText('Waits for an answer');
  await expect(row(page, EXPLAIN)).not.toContainText('New');
  await expect(row(page, EXPLAIN)).toContainText('Round 2 · 4 of 5 checks passed');

  await page.getByRole('link', { name: EXPORT, exact: true }).click();
  await expect(page).toHaveURL(new RegExp(`/runs/${ASKS}$`));
  await expect(page.locator('.session__title')).toHaveText(EXPORT);
  await page.goBack();
  await expect(page.getByRole('link', { name: 'Runs · 1 new' })).toBeVisible();
  await expect(row(page, EXPORT)).not.toContainText('New');

  await first({ state: 'waiting_for_person' });
  await expect(page.getByRole('link', { name: 'Runs · 2 new' }), 'another state is new again').toBeVisible();
  await expect(row(page, EXPORT)).toContainText('Pull request to review');
});

test('the list is narrowed by whose the runs are, how they stand and words, and its address keeps that', async ({ page, yw }) => {
  await seedRuns(yw);
  await openRuns(page, yw);
  await page.getByRole('link', { name: 'Everyone', exact: true }).click();
  await expect(rows(page)).toHaveCount(4);
  await expect(row(page, TITLES.queued)).toContainText('alice');
  await expect(row(page, TITLES.queued)).not.toContainText('New');
  await expect(page.getByRole('button', { name: `Actions for ${TITLES.queued}` })).toHaveCount(0);
  await expect(titles(page).filter({ hasText: TITLES.queued }), 'what it did is for alice alone').toHaveAttribute('href', /\/items\/\d+$/);
  await expect(titles(page).filter({ hasText: EXPLAIN })).toHaveAttribute('href', new RegExp(`/runs/${WORKS}$`));

  await page.getByRole('link', { name: 'At work', exact: true }).click();
  await expect(titles(page)).toHaveText([EXPLAIN, TITLES.queued]);
  await page.getByRole('searchbox', { name: 'Find a run' }).pressSequentially('EXPLAIN');
  await expect(titles(page)).toHaveText([EXPLAIN]);
  await page.reload();
  await expect(titles(page)).toHaveText([EXPLAIN]);
  await expect(page.getByRole('searchbox', { name: 'Find a run' })).toHaveValue('EXPLAIN');

  await page.getByRole('searchbox', { name: 'Find a run' }).fill('refund');
  await expect(page.getByRole('status').filter({ hasText: 'No run is under “At work” and has “refund”' })).toBeVisible();
  await page.getByRole('button', { name: 'Clear filters' }).click();
  await expect(rows(page)).toHaveCount(4);
  await expect(page.getByRole('searchbox', { name: 'Find a run' })).toBeFocused();
});

test('a run is named, pinned and put away from the keyboard, and the focus stays with the rows', async ({ page, yw }) => {
  await seedRuns(yw);
  await openRuns(page, yw);
  await page.getByRole('button', { name: `Actions for ${PRINT}` }).focus();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('menuitem')).toHaveText([
    'Rename…', 'Pin to the top', 'Move to the archive', 'Start another like it…', 'Delete its work…',
  ]);
  await page.keyboard.press('Enter');
  const form = page.getByRole('dialog', { name: `Rename “${PRINT}”` });
  await expect(form.getByLabel('Name')).toBeFocused();
  await page.keyboard.type('Second try');
  await page.keyboard.press('Enter');
  await expect(said(page)).toHaveText('The run is called “Second try” now.');
  await expect(row(page, 'Second try')).toContainText(PRINT);
  await expect(page.getByRole('button', { name: 'Actions for Second try' })).toBeFocused();

  await pick(page, 'Second try', 'Pin to the top');
  await expect(titles(page)).toHaveText(['Second try', EXPORT, EXPLAIN]);
  await expect(row(page, 'Second try')).toContainText('Pinned');
  await expect(page.getByRole('button', { name: 'Actions for Second try' })).toBeFocused();

  await pick(page, 'Second try', 'Move to the archive');
  await expect(titles(page)).toHaveText([EXPORT, EXPLAIN]);
  await expect(page.getByRole('link', { name: EXPORT, exact: true })).toBeFocused();
  await page.getByRole('button', { name: `Actions for ${EXPLAIN}` }).click();
  await expect(page.getByRole('menuitem'), 'one at work is not put away').toHaveText(['Rename…', 'Pin to the top']);
  await page.keyboard.press('Escape');

  await page.getByRole('link', { name: 'Archived', exact: true }).click();
  await expect(titles(page)).toHaveText(['Second try']);
  await pick(page, 'Second try', 'Bring back');
  await expect(page.getByRole('status').filter({ hasText: 'No run of yours is under “Archived”.' })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Agents', exact: true })).toBeFocused();
});

test('the name of a run is everybody’s, and the note about it its member’s alone', async ({ page, yw }) => {
  const { asks } = await seedRuns(yw);
  await openItem(page, yw, asks);
  const runs = part(windowOf(page, 'widgets#4'), 'Run');
  await runs.getByRole('button', { name: 'Rename…' }).click();
  const form = page.getByRole('dialog', { name: 'Rename the run of widgets#4' });
  await form.getByLabel('Name').fill('Small fix');
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(form).toHaveCount(0);
  await expect(runs).toContainText('Small fix');

  await runs.getByRole('button', { name: 'Write a note' }).click();
  await expect(runs).toContainText('agents do not read it');
  await runs.getByLabel('Your note about the run').fill('Ask carol about the format\nThen the total');
  await page.reload();
  await expect(runs.getByLabel('Your note about the run'), 'what was typed outlives a reload').toHaveValue('Ask carol about the format\nThen the total');
  await runs.getByRole('button', { name: 'Save' }).click();
  await expect(runs.getByRole('button', { name: 'Change the note' })).toBeFocused();
  await page.reload();
  expect(await runs.getByText('Ask carol about the format').innerText(), 'its lines stay').toBe('Ask carol about the format\nThen the total');
  await expect(runs).toContainText('Small fix');
  await page.goto(`${yw.url}/ui/kanban/items/${asks}/runs/${ASKS}`);
  await expect(page.locator('.session__name')).toHaveText('Small fix');

  endSessions(yw.database);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${asks}`);
  await expect(runs).toContainText('Small fix');
  await expect(runs).not.toContainText('Ask carol');
  await expect(runs.getByRole('button', { name: 'Rename…' })).toHaveCount(0);
});

test('a long list is shown by the page, and the focus goes on with the first run that was added', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  const claimedAt = await claimItem(yw.url, yw.memberToken, queued, await openSession(yw.url, yw.memberToken, 'bob-desk'));
  const keys = Array.from({ length: 52 }, (_, at) => `r-${String(at).padStart(12, '0')}`);
  for (const run of keys) {
    await runOn(yw.url, yw.memberToken, queued, run, claimedAt)({ state: 'implementing' });
  }
  await openRuns(page, yw);
  await expect(rows(page)).toHaveCount(50);
  await page.getByRole('button', { name: 'Show more' }).click();
  await expect(rows(page)).toHaveCount(52);
  await expect(page.getByRole('button', { name: 'Show more' })).toHaveCount(0);
  await expect(rows(page).nth(50).getByRole('link', { name: TITLES.queued })).toBeFocused();
});

test('a list that cannot be read says so, and is read again when the person asks', async ({ page, yw }) => {
  await seedRuns(yw);
  await page.route('**/ui/api/runs?*', (route) => route.fulfill({ status: 503, json: {} }));
  await openRuns(page, yw);
  await expect(page.getByRole('alert').filter({ hasText: 'The runs could not be read.' })).toBeVisible();
  await page.unroute('**/ui/api/runs?*');
  await page.getByRole('button', { name: 'Read them again' }).click();
  await expect(rows(page)).toHaveCount(3);
  await expect(page.getByRole('heading', { name: 'Agents', exact: true }), 'the pressed button is gone').toBeFocused();
});

test('a project that moved away shows its runs, and nothing to do with them', async ({ page, yw }) => {
  await seedRuns(yw);
  moveProjects(yw.database);
  await openRuns(page, yw);
  await expect(rows(page)).toHaveCount(3);
  await expect(page.getByRole('button', { name: /^Actions for/ })).toHaveCount(0);
});

test('a member without a run reads how one starts', async ({ page, yw }) => {
  await seedWidgets(yw);
  await openRuns(page, yw);
  await expect(page.getByRole('heading', { name: 'You have no runs here' })).toBeVisible();
  await expect(page.getByRole('main')).toContainText('Claim a ready item on the board and choose “My agents”.');
  await page.getByRole('button', { name: 'everyone’s runs' }).click();
  await expect(page.getByRole('heading', { name: 'Nobody has a run here' })).toBeVisible();
  await page.getByRole('button', { name: 'in the archive' }).click();
  await expect(page.getByRole('link', { name: 'Archived', exact: true })).toHaveAttribute('aria-current', 'true');
});

test('a machine in the settings leads to the member’s runs there, and one button to those of every machine', async ({ page, yw }) => {
  const { first, second } = await seedRuns(yw);
  const DESK = { id: '00000000000000000000000000000b0b', host: 'bob-desk' };
  await first({ state: 'waiting_for_answer', machine: { id: '00000000000000000000000000000a1a', host: 'bob-air' } });
  await second({ state: 'merged', machine: DESK });
  await listenForRuns(yw.url, yw.memberToken, CHECKOUTS.bob, DESK);

  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/settings`);
  await page.getByRole('link', { name: 'Runs on bob-desk' }).click();
  await expect(titles(page)).toHaveText([EXPLAIN]);
  const only = page.getByRole('button', { name: 'On bob-desk: show the runs of every machine' });
  await page.getByRole('link', { name: 'At work', exact: true }).click();
  await expect(page.getByRole('status').filter({ hasText: 'No run of yours worked on bob-desk and is under “At work”.' })).toBeVisible();
  await page.getByRole('link', { name: 'All', exact: true }).click();
  await pick(page, EXPLAIN, 'Move to the archive');
  await expect(page.getByRole('status').filter({ hasText: 'Your runs on bob-desk are all in the archive.' })).toBeVisible();
  await page.getByRole('button', { name: 'in the archive' }).click();
  await expect(titles(page)).toHaveText([EXPLAIN]);
  await page.getByRole('link', { name: 'All', exact: true }).click();
  await only.click();
  await expect(titles(page)).toHaveText([EXPORT, PRINT]);
  await expect(page.getByRole('searchbox', { name: 'Find a run' })).toBeFocused();
  await expect(only).toHaveCount(0);
});
