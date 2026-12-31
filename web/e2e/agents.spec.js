// @ts-check
/**
 * The agents at work, in a real browser against the real server: whoever looks sees each under a name
 * made from its task, and sees it walk to another room as its run goes on and leave when the item is
 * done, without a reload. What an agent does now is told to the member who runs it alone. The office
 * stands still when its person says so or wants less motion, and says from when it is when it cannot
 * be read or followed.
 */

import { expect, test } from './fixtures.js';
import { sendSteps, startRun } from './machine-api.js';
import { expectSameDocument, markDocument } from './same-document.js';
import { TITLES, seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';
import { completeItem, handToQa, holdForDecision, importItems, tellQa } from './yw-api.js';

/** @typedef {import('@playwright/test').Page} Page */

const RUN = 'r-0123456789ab';

/** What the agent of the queued item is called. */
const NAME = 'Search Invoices';

/** @param {Page} page */
const agents = (page) => page.getByRole('list', { name: 'Agents' }).locator('> li');

/** The sign of a room, with how many agents are in it. @param {Page} page @param {string} name */
const room = (page, name) => page.locator('.office__rooms span').filter({ hasText: name });

/** Where an agent stands in the office. @param {Page} page */
const placeOf = (page) => page.locator('.office__name').filter({ hasText: NAME }).boundingBox();

/** What the page says when it does not follow the work. @param {Page} page */
const strip = (page) => page.locator('[data-connection]');

/** Whether the picture is another one a moment later. @param {Page} page */
const moves = (page) => page.evaluate(async () => {
  const canvas = /** @type {HTMLCanvasElement} */ (document.querySelector('.office__stage canvas'));
  const before = canvas.toDataURL();
  for (let frames = 0; frames < 60; frames += 1) {
    await new Promise(requestAnimationFrame);
    if (canvas.toDataURL() !== before) {
      return true;
    }
  }
  return false;
});

/** @param {Page} page @param {string} url @param {string} token */
async function openAgents(page, url, token) {
  await signIn(page, url, token);
  await page.goto(`${url}/ui/agents`);
  await expect(page.getByRole('heading', { name: 'Agents', exact: true })).toBeVisible();
}

test('an agent goes from room to room as its run goes on, and leaves when its item is done', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  await report({ state: 'implementing' });
  await openAgents(page, yw.url, yw.memberToken);
  await markDocument(page);

  await expect(agents(page)).toHaveCount(1);
  await expect(agents(page)).toContainText([NAME]);
  await expect(agents(page)).toContainText(TITLES.queued);
  await expect(agents(page)).toContainText('alice');
  await expect(agents(page)).toContainText(/started .+just now/);
  await expect(room(page, 'Working')).toHaveText('Working1');
  await agents(page).getByRole('link', { name: NAME }).focus();
  await expect(page.locator('.office__name.is-pointed')).toHaveText(NAME);
  const desk = await placeOf(page);

  await report({ state: 'checking' });
  await expect(room(page, 'Checks')).toHaveText('Checks1');
  await expect(room(page, 'Working')).toHaveText('Working0');
  await expect(agents(page)).toContainText('Checks are running');
  await expect.poll(async () => {
    const at = await placeOf(page);
    return at !== null && desk !== null && Math.hypot(at.x - desk.x, at.y - desk.y) > 40;
  }).toBe(true);

  await completeItem(yw.url, yw.adminToken, seeded.queued);
  await expect(agents(page)).toHaveCount(0);
  await expect(page.getByRole('heading', { name: 'Nobody works here yet' })).toBeVisible();
  await expect(page.locator('.office__name')).toHaveCount(0, { timeout: 15_000 });
  await expect(page.getByRole('button', { name: 'Pause' })).toBeVisible();
  await expectSameDocument(page);
  await page.getByRole('link', { name: 'To the board' }).click();
  await expect(page).toHaveURL(`${yw.url}/ui/kanban`);
});

test('once its item waits for people, the list and the board say so of an agent, whatever its run told last', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  await report({ state: 'implementing' });
  await openAgents(page, yw.url, yw.memberToken);
  await expect(agents(page)).toContainText('Implementing');

  await holdForDecision(yw.url, yw.adminToken, seeded.queued, 'Which index is searched?');
  await expect(agents(page)).toContainText('Waits for a decision');
  await expect(room(page, 'Needs you')).toHaveText('Needs you1');

  await handToQa(yw.url, yw.adminToken, seeded.queued, 'it is on the test server');
  await expect(agents(page)).toContainText('Waits for QA');
  await page.goto(`${yw.url}/ui/kanban`);
  const card = page.getByRole('article').filter({ hasText: TITLES.queued });
  await expect(card).toContainText('Waits for QA');
  await expect(card).not.toContainText('Implementing');
});

test('an agent whose work stands still after its check is with its person, who reads why and decides in the window', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  await report({ state: 'waiting_for_person' });
  await handToQa(yw.url, yw.adminToken, seeded.queued, 'it is on the test server');
  await openAgents(page, yw.url, yw.memberToken);
  await markDocument(page);
  await expect(agents(page)).toContainText('Waits for QA');
  await expect(room(page, 'Resting')).toHaveText('Resting1');

  await tellQa(yw.url, yw.adminToken, seeded.queued, {
    result: 'blocked', commit: '3f2a91c04be7d18f', summary: 'The invoice shows two addresses', needs_person: 'Which address should the invoice show?',
  });
  await expect(agents(page)).toContainText('QA blocked');
  await expect(agents(page)).toContainText('It waits for a decision: Which address should the invoice show?');
  await expect(room(page, 'Needs you')).toHaveText('Needs you1');
  await expect(page.getByText('0 at work, 0 waiting for you')).toBeVisible();
  await expectSameDocument(page);

  await agents(page).getByRole('link', { name: NAME }).click();
  const window = page.getByRole('dialog');
  const checked = window.locator('.item-facts > div').filter({ has: page.locator('dt', { hasText: /^QA$/ }) });
  await expect(checked).toContainText(/QA blocked\s*3f2a91c.*alice.*The invoice shows two addresses/);
  await window.getByRole('button', { name: 'Lift…' }).click();
  await page.getByRole('textbox', { name: 'Why' }).fill('The billing address');
  await page.getByRole('button', { name: 'Lift the hold', exact: true }).click();
  await expect(window.getByRole('button', { name: 'Lift…' })).toHaveCount(0);
  await expect(checked).toContainText('QA blocked');

  await page.goto(`${yw.url}/ui/agents`);
  await expect(room(page, 'Resting')).toHaveText('Resting1');
  await expect(agents(page)).toContainText('QA blocked');
  await expect(agents(page)).not.toContainText('It waits for a decision');
});

test('what a check left is still decided once the item is done: its agent waits until somebody lifts the hold in the window', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  await report({ state: 'waiting_for_person' });
  await handToQa(yw.url, yw.adminToken, seeded.queued, 'it is on the test server');
  await tellQa(yw.url, yw.adminToken, seeded.queued, {
    result: 'blocked', summary: 'The invoice shows two addresses', needs_person: 'Which address should the invoice show?',
  });
  await completeItem(yw.url, yw.adminToken, seeded.queued);
  await openAgents(page, yw.url, yw.memberToken);
  await expect(room(page, 'Needs you')).toHaveText('Needs you1');
  await expect(agents(page)).toContainText('It waits for a decision: Which address should the invoice show?');

  await agents(page).getByRole('link', { name: NAME }).click();
  const window = page.getByRole('dialog');
  const hold = window.getByRole('listitem').filter({ hasText: 'Which address should the invoice show?' });
  await hold.getByRole('button', { name: 'Lift…' }).click();
  await page.getByRole('textbox', { name: 'Why' }).fill('The billing address');
  await page.getByRole('button', { name: 'Lift the hold', exact: true }).click();
  await expect(hold).toHaveCount(0);

  await page.goto(`${yw.url}/ui/agents`);
  await expect(page.getByRole('heading', { name: 'Nobody works here yet' })).toBeVisible();
  await expect(room(page, 'Needs you')).toHaveText('Needs you0');
});

test('a room with more agents than places says how many of them it shows', async ({ page, yw }) => {
  await seedWidgets(yw);
  const areas = ['billing', 'orders', 'stock', 'labels', 'prices', 'refunds', 'taxes'];
  const items = await importItems(yw.url, yw.adminToken, areas.map((area, at) => ({ ref: `gh:acme/widgets#${20 + at}`, title: `Search in ${area}`, priority: 2 })));
  for (const [at, item] of items.entries()) {
    await (await startRun(yw.url, yw.adminToken, item, 'alice-laptop', `r-00000000000${at}`))({ state: 'implementing' });
  }
  await openAgents(page, yw.url, yw.memberToken);
  await expect(agents(page)).toHaveCount(7);
  await expect(room(page, 'Working')).toHaveText('Working6 of 7');
  await expect(page.locator('.office__name')).toHaveCount(6);
});

test('what an agent does now is told to the member who runs it alone', async ({ page, browser, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  await report({ state: 'implementing' });
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [
    { kind: 'entered', state: 'implementing', round: 1, program: 'Some Agent' },
    { kind: 'helper_started', helper: 'toolu_1', call: null, role: 'Explore', title: 'Find where a total is rounded', task: { start: 'Name the file.' } },
    { kind: 'called', call: 'c-1', tool: 'Bash', does: 'run', title: 'cargo clippy', input: null },
  ]);
  const context = await browser.newContext();
  const teammate = await context.newPage();
  /** @type {string[]} */
  const asked = [];
  teammate.on('request', (request) => asked.push(new URL(request.url()).pathname));

  await openAgents(teammate, yw.url, yw.memberToken);
  await openAgents(page, yw.url, yw.adminToken);
  await expect(agents(page)).toContainText('cargo clippy');
  await expect(page.getByRole('list', { name: `Helpers of ${NAME}` })).toContainText('Find where a total is rounded');
  await expect(agents(teammate)).toContainText([NAME]);
  await expect(agents(teammate)).not.toContainText('cargo clippy');
  await expect(agents(teammate)).not.toContainText('Find where a total is rounded');
  expect(asked.filter((path) => path.includes('/runs/'))).toEqual([]);

  for (const link of [NAME, '#3']) {
    await agents(teammate).getByRole('link', { name: link }).first().click();
    await expect(teammate).toHaveURL(`${yw.url}/ui/kanban/items/${seeded.queued}`);
    await teammate.goBack();
  }
  await context.close();

  await page.route(`**/ui/api/runs/${RUN}/steps*`, (route) => route.fulfill({ status: 503 }));
  await expect(agents(page)).toContainText('Last seen cargo clippy', { timeout: 15_000 });
  await page.unroute(`**/ui/api/runs/${RUN}/steps*`);

  await agents(page).getByRole('link', { name: NAME }).click();
  await expect(page).toHaveURL(`${yw.url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`);
  await expect(page.getByRole('navigation', { name: 'Agents of this run' }).getByRole('link', { name: NAME })).toBeVisible();
});

test('the office moves until it is paused, and never for a person who wants less motion', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await (await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN))({ state: 'implementing' });
  await openAgents(page, yw.url, yw.memberToken);

  await expect(agents(page)).toHaveCount(1);
  expect(await moves(page)).toBe(true);
  await page.getByRole('button', { name: 'Pause' }).click();
  await expect(page.getByRole('button', { name: 'Play' })).toBeVisible();
  await expect.poll(() => moves(page)).toBe(false);
  await page.getByRole('button', { name: 'Play' }).click();
  await expect.poll(() => moves(page)).toBe(true);

  await page.emulateMedia({ reducedMotion: 'reduce' });
  await expect(page.getByRole('button', { name: /Pause|Play/ })).toHaveCount(0);
  await expect.poll(() => moves(page)).toBe(false);
});

test('an office whose events do not arrive stands still until they do again', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await (await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN))({ state: 'implementing' });
  await page.route('**/ui/events/stream*', (route) => route.fulfill({ status: 503 }));
  await openAgents(page, yw.url, yw.memberToken);
  await expect(agents(page)).toHaveCount(1);
  await expect(strip(page)).toContainText('This page does not follow the work by itself.', { timeout: 10_000 });
  await expect(page.getByRole('button', { name: 'Pause' })).toHaveCount(0);
  await expect.poll(() => moves(page)).toBe(false);

  await page.unroute('**/ui/events/stream*');
  await expect(strip(page)).toBeEmpty({ timeout: 15_000 });
  await expect.poll(() => moves(page)).toBe(true);
});

test('an office that cannot be read again stands still and says from when it is', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  await report({ state: 'implementing' });
  await openAgents(page, yw.url, yw.memberToken);
  await expect(room(page, 'Working')).toHaveText('Working1');

  await page.route('**/ui/api/kanban', (route) => route.fulfill({ status: 503 }));
  await report({ state: 'checking' });
  const note = strip(page);
  await expect(note).toContainText('This is how it was at');
  await expect(page.getByRole('button', { name: 'Pause' })).toHaveCount(0);
  await expect(room(page, 'Working')).toHaveText('Working1');

  await page.unroute('**/ui/api/kanban');
  await note.getByRole('button', { name: 'Read it again' }).click();
  await expect(room(page, 'Checks')).toHaveText('Checks1');
  await expect(note).toBeEmpty();
});

test('on a desktop the office is the wide one, however little room the window leaves it', async ({ page, yw }) => {
  await seedWidgets(yw);
  await openAgents(page, yw.url, yw.memberToken);
  for (const size of [{ width: 1200, height: 800 }, { width: 1270, height: 800 }, { width: 1440, height: 540 }]) {
    await page.setViewportSize(size);
    await expect.poll(async () => {
      const office = await page.locator('.office__stage').boundingBox();
      return office !== null && office.width > office.height;
    }, { message: `${size.width}×${size.height}` }).toBe(true);
  }
});

test('on a phone the rooms stand under each other, and nothing goes past the edge', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await (await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN))({ state: 'implementing' });
  await page.setViewportSize({ width: 390, height: 844 });
  await openAgents(page, yw.url, yw.memberToken);
  await expect(agents(page)).toHaveCount(1);

  const office = await page.locator('.office__stage').boundingBox();
  expect(office !== null && office.height > office.width).toBe(true);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
});
