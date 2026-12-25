// @ts-check
/**
 * What a run did, in the window of its item, in a real browser against the real server: the member who
 * runs it goes there from the item and sees new steps without a reload; what they opened stays open;
 * a failed command says so while folded. The steps of a helper have an address of their own. What is
 * read keeps its place when older steps come before it and new ones after it. The steps of an earlier
 * run are still there, and a teammate is told whose run it is and shown none.
 */

import { expect, test } from './fixtures.js';
import { expectSameDocument, markDocument } from './same-document.js';
import { TITLES, seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';
import { runOn, sendSteps, startRun } from './yw-api.js';

const RUN = 'r-0123456789ab';

/** @param {string} words */
const said = (words) => ({ kind: 'said', text: { start: words } });

/** @param {string} call @param {string} title */
const ran = (call, title) => ({ kind: 'called', call, tool: 'Bash', does: 'run', title, input: null });

/** @param {string} call @param {string} output @param {number} [exit] */
const answered = (call, output, exit = 0) => ({ kind: 'answered', call, failed: exit !== 0, exit, output: { start: output } });

const STARTED = { kind: 'entered', state: 'implementing', round: 1, program: 'Some Agent' };

const HELPER = [
  { kind: 'helper_started', helper: 'toolu_1', call: null, role: 'Explore', title: 'Find where a total is rounded', task: { start: 'Name the file and the line.' } },
  { ...said('It is in round.rs'), agent: 'toolu_1' },
];

/** The steps in the window of an item. @param {import('@playwright/test').Page} page */
const steps = (page) => page.getByRole('region', { name: 'Steps' });

test('the member who runs it sees what the agent does as it does it, and what they opened stays open', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  await report({ state: 'implementing' });
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [STARTED, said('I read the tests first'), ran('c-1', 'cargo test'), answered('c-1', 'expected 3, was 2', 101)]);

  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${seeded.queued}`);
  await page.getByRole('link', { name: 'What the agent does' }).click();
  await expect(page).toHaveURL(`${yw.url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`);
  await expect(page.getByRole('heading', { name: TITLES.queued })).toBeFocused();
  await markDocument(page);

  const failed = steps(page).locator('summary').filter({ hasText: 'cargo test' });
  await expect(failed).toContainText('failed · exit 101');
  await expect(steps(page)).not.toContainText('expected 3, was 2');
  await failed.click();
  await expect(steps(page)).toContainText('expected 3, was 2');

  await sendSteps(yw.url, yw.adminToken, RUN, 5, [ran('c-2', 'cargo clippy')]);
  await expect(page.getByRole('dialog')).toContainText('Now');
  await expect(page.locator('.nowline')).toContainText('cargo clippy');
  await expect(steps(page)).toContainText('expected 3, was 2');
  await expectSameDocument(page);
});

test('a change shows its lines, a long output what is missing from it, and an agent that broke off what it left', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  await report({ state: 'implementing' });
  const cut = { start: 'running 900 tests\n', left_out: 48_000, end: 'test result: FAILED\n' };
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [
    STARTED,
    ran('c-0', 'cargo build'),
    { kind: 'cut_off' },
    { kind: 'thought', text: null, took_ms: 4000 },
    { kind: 'edited', call: null, path: 'src/round.rs', change: 'changed', diff: { start: '@@ -1 +1,2 @@\n-total.floor()\n+total.round()\n+    .into()\n' } },
    ran('c-1', 'cargo test'),
    { kind: 'answered', call: 'c-1', failed: true, exit: 101, output: cut },
  ]);

  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`);
  await expect(steps(page)).toContainText('Thought for 4 s');
  await expect(steps(page).locator('.entry').filter({ hasText: 'cargo build' })).toContainText('did not finish');
  await expect(steps(page)).toContainText('The agent broke off here');

  const change = steps(page).locator('summary').filter({ hasText: 'src/round.rs' });
  await expect(change).toContainText('+2 −1');
  await change.click();
  const lines = steps(page).getByRole('group', { name: 'The change of src/round.rs' });
  await expect(lines.locator('.is-del')).toHaveText('-total.floor()');
  await expect(lines.locator('.is-add')).toHaveText(['+total.round()', '+    .into()']);

  await steps(page).locator('summary').filter({ hasText: 'cargo test' }).click();
  const printed = steps(page).getByRole('group', { name: 'What it printed' });
  await expect(printed).toContainText(/running 900 tests\s*… 48 KB left out …\s*test result: FAILED/);
});

test('a helper’s steps have an address, and lead back to its agent and to the item', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  await report({ state: 'implementing' });
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [STARTED, ...HELPER, said('I wait for it')]);

  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`);
  await expect(steps(page)).toContainText('I wait for it');
  await expect(steps(page)).not.toContainText('It is in round.rs');
  await steps(page).getByRole('link', { name: 'Find where a total is rounded' }).click();
  await expect(steps(page)).toContainText('It is in round.rs');
  await expect(steps(page)).not.toContainText('I wait for it');

  await page.reload();
  await expect(page.getByRole('heading', { name: 'Find where a total is rounded' })).toBeFocused();
  await expect(steps(page)).toContainText('Name the file and the line.');

  await page.getByRole('navigation', { name: 'Agents of this run' }).getByRole('link', { name: 'Search Invoices' }).click();
  await expect(steps(page)).toContainText('I wait for it');
  await page.getByRole('link', { name: 'Back to the item' }).click();
  await expect(page).toHaveURL(`${yw.url}/ui/kanban/items/${seeded.queued}`);
  await expect(page.getByRole('heading', { name: TITLES.queued })).toBeFocused();
});

test('what is read keeps its place when older steps come before it and new ones after it', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  await report({ state: 'implementing' });
  await sendSteps(yw.url, yw.adminToken, RUN, 1, Array.from({ length: 250 }, (_, at) => said(`Step number ${at + 1}.`)));

  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`);
  await expect(steps(page).getByText('Step number 250.')).toBeInViewport();
  await expect(page.getByRole('heading', { name: TITLES.queued })).toBeFocused();
  await expect(steps(page).getByText('Step number 250.')).toBeInViewport();
  await expect(steps(page).getByText('Step number 150.')).toHaveCount(0);

  const read = steps(page).getByText('Step number 160.');
  await read.evaluate((element) => element.scrollIntoView({ block: 'start' }));
  const place = async () => Math.round((await read.boundingBox())?.y ?? 0);
  const before = await place();
  await expect(steps(page).getByText('Step number 60.')).toHaveCount(1);
  expect(Math.abs(await place() - before)).toBeLessThan(3);

  await sendSteps(yw.url, yw.adminToken, RUN, 251, [said('Step number 251.')]);
  const below = page.getByRole('button', { name: 'New steps below' });
  await expect(below).toBeVisible();
  expect(Math.abs(await place() - before)).toBeLessThan(3);
  await below.click();
  await expect(steps(page).getByText('Step number 251.')).toBeInViewport();
  await expect(below).toHaveCount(0);
});

test('the steps of an earlier run are still there', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const [first, second] = ['r-00000000000a', 'r-00000000000b'];
  await runOn(yw.url, yw.adminToken, seeded.queued, first)({ state: 'failed', reason: 'The fix rounds are spent' });
  await sendSteps(yw.url, yw.adminToken, first, 1, [STARTED, said('I tried to round half up')]);
  await runOn(yw.url, yw.adminToken, seeded.queued, second)({ state: 'preparing' });

  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${seeded.queued}`);
  await page.getByText('1 earlier run').click();
  await page.locator(`a[href$="/runs/${first}"]`).click();
  await expect(steps(page)).toContainText('I tried to round half up');
  await expect(steps(page)).toContainText('The fix rounds are spent');
});

test('a teammate is told whose run it is, and is shown none of its steps', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  await report({ state: 'implementing' });
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [STARTED, said('I read the tests first')]);

  /** @type {string[]} */
  const asked = [];
  page.on('request', (request) => asked.push(new URL(request.url()).pathname));
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`);
  await expect(page.getByRole('heading', { name: /^This run is alice/ })).toBeVisible();
  await expect(page.getByRole('dialog')).not.toContainText('I read the tests first');
  expect(asked.filter((path) => path.endsWith('/steps'))).toEqual([]);
});
