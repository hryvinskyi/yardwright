// @ts-check
/**
 * What a run did, in the window of its item, in a real browser against the real server: the member who
 * runs it goes there from the item and sees new steps without a reload; what they opened stays open;
 * a failed command says so while folded. What the run took stands above. The steps of a helper have
 * an address of their own. What is read keeps its place when older steps come before it and new ones
 * after it. In a short window the whole session scrolls, so that a step is seen there too. How large the
 * talk of the agent is stands above, and among the steps what it was refused and what a reviewer found.
 * Pictures go to the agent with the person's words, and so does what they ask for: a new session, or other
 * agents. While the pull request waits, another agent looks at it on request, and what a reviewer found goes
 * to the agent once the person has chosen and sent it. The person sends the run back to an earlier answer, and
 * from there to where it was before. The person goes between their own words, and from a
 * file in a step to all the run changed in it.
 * The steps of an earlier run are still there, and a teammate is told whose run it is and shown none.
 */

import { expect, test } from './fixtures.js';
import { DOT, give } from './give-files.js';
import {
  endOrder,
  hearAll,
  heardWords,
  oldYwComes,
  runOn,
  sayToRun,
  seeWords,
  sendSteps,
  sendWordPicture,
  startRun,
  takeOrder,
  takeWords,
  tellChanges,
} from './machine-api.js';
import { CHECKOUT, MACHINE, keepsAsking } from './run-machine.js';
import { expectSameDocument, markDocument } from './same-document.js';
import { takesCommands } from './sealed-machine.js';
import { TITLES, seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';
import { claimFrom, releaseItem } from './yw-api.js';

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

/** What a run took: some of its cost was not told. */
const SPENDING = {
  time_ms: { taken: 2_460_000, limit: 7_200_000 },
  cost_micros: { taken: 1_420_000, partial: true, limit: 10_000_000 },
  tokens: { taken: 1_240_000 },
  fixes: { taken: 1, limit: 3 },
};

/** The steps in the window of an item. @param {import('@playwright/test').Page} page */
const steps = (page) => page.getByRole('region', { name: 'Steps' });

test('the member who runs it sees what the agent does as it does it, and what they opened stays open', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  await report({ state: 'implementing', spending: SPENDING });
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [STARTED, said('I read the tests first'), ran('c-1', 'cargo test'), answered('c-1', 'expected 3, was 2', 101)]);

  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${seeded.queued}`);
  await page.getByRole('link', { name: 'What the agent does' }).click();
  await expect(page).toHaveURL(`${yw.url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`);
  await expect(page.getByRole('heading', { name: TITLES.queued })).toBeFocused();
  await expect(page.locator('.session__spent')).toHaveText(/Worked\s*41 min of 2 h\s*Cost\s*at least \$1\.42 of \$10\.00\s*Tokens\s*1\.2M\s*Fix rounds\s*1 of 3/);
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

test('the person sees how large the talk is, what the agent was refused and where to allow it, and what a reviewer found', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const machine = await takesCommands(yw.url, yw.adminToken);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  const talk = { number: 1, program: 'Some Agent', began_at: '2026-03-02T09:05:00Z', context: { used: 410_000, window: 1_000_000 }, shortened: 1 };
  await report({ state: 'implementing', machine: MACHINE, spending: SPENDING, sessions: { current: 1, list: [talk] } });
  await tellChanges(yw.url, yw.adminToken, RUN, '4ead'.repeat(10), [{ path: 'src/round.rs', kind: 'changed', added: 1, removed: 1, patch: { text: '@@ -1 +1 @@\n-old\n+new\n' } }]);
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [STARTED, { ...ran('c-1', './tool fetch'), input: { start: './tool fetch --all' } }]);

  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`);
  await expect(page.locator('.session__spent')).toHaveText(/Fix rounds\s*1 of 3\s*Context\s*41% of 1M tokens, shortened once$/);
  const refused = steps(page).locator('.entry').filter({ hasText: './tool fetch' });
  await expect(refused).toContainText('running');
  await expect(refused).not.toContainText('--all');

  const text = '<b>Round</b> it **once**.\n  See [the rule](https://example.com/rule).';
  await sendSteps(yw.url, yw.adminToken, RUN, 3, [
    { kind: 'answered', call: 'c-1', failed: true, exit: null, refused: 'can_allow', output: { start: 'This command needs an approval' } },
    { ...said('All of it for a page that knows no reviews'), review: { decision: 'revise', findings: [{ path: 'src/round.rs', line: 12, text: { start: text } }], left_out: 3 } },
  ]);
  const review = steps(page).locator('.entry').filter({ hasText: 'Review' });
  const areShown = async () => {
    await expect(refused.locator('summary')).toContainText('Not allowed');
    await expect(refused).toContainText('Nobody can allow one action while the agent works.');
    await expect(refused).toContainText('This command needs an approval');
    await expect(review).toContainText('Asked for changes');
    await expect(review.getByRole('listitem')).toHaveText(`src/round.rs:12${text}`, { useInnerText: false });
    await expect(review.getByRole('link')).toHaveText(['src/round.rs']);
    await expect(review).toContainText('3 more are not kept here.');
    await expect(steps(page)).not.toContainText('All of it for a page that knows no reviews');
  };
  await areShown();
  await page.reload();
  await areShown();

  await refused.getByRole('link', { name: '“Commands…”' }).click();
  await expect(page).toHaveURL(`${yw.url}/ui/settings#settings-machines`);
  await expect(page.getByRole('button', { name: 'Change the commands on alice-laptop · api' })).toBeInViewport();
  await machine.stop();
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

test('in a short window the whole session scrolls, and a step is seen there', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  await report({ state: 'implementing', spending: SPENDING });
  await sendSteps(yw.url, yw.adminToken, RUN, 1, Array.from({ length: 30 }, (_, at) => said(`Step number ${at + 1}.`)));

  await page.setViewportSize({ width: 720, height: 450 });
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`);
  await expect(steps(page)).toContainText('Step number 30.');
  // A script also scrolls what a person cannot, so the wheel does it.
  await page.getByRole('heading', { name: TITLES.queued }).hover();
  await page.mouse.wheel(0, 2000);
  await expect(steps(page).getByText('Step number 30.')).toBeInViewport({ ratio: 1 });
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
  await read.selectText();
  const place = async () => Math.round((await read.boundingBox())?.y ?? 0);
  const before = await place();
  await expect(steps(page).getByText('Step number 60.')).toHaveCount(1);
  expect(Math.abs(await place() - before)).toBeLessThan(3);
  expect(await page.evaluate(() => document.getSelection()?.toString())).toContain('Step number 160.');

  await sendSteps(yw.url, yw.adminToken, RUN, 251, [said('Step number 251.')]);
  const below = page.getByRole('button', { name: 'New steps below' });
  await expect(below).toBeVisible();
  expect(Math.abs(await place() - before)).toBeLessThan(3);
  await below.click();
  await expect(steps(page).getByText('Step number 251.')).toBeInViewport();
  await expect(below).toHaveCount(0);
});

test('the agent is told something, which is changed until it hears it, and is then among its steps', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  await report({ state: 'implementing' });
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [STARTED, said('I replace the button')]);

  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`);
  const tell = page.getByRole('group', { name: 'Tell the agent' });
  const field = tell.getByRole('textbox', { name: 'Tell the agent something' });
  await field.fill('Keep the button');
  await tell.getByRole('button', { name: 'Tell it' }).click();
  await expect(tell).toContainText('Keep the button');
  await expect(tell).toContainText('The agent hears it when it is done with what it does now.');
  await expect(field).toHaveCount(0);

  await tell.getByRole('button', { name: 'Change it' }).click();
  await expect(field).toHaveValue('Keep the button');
  await expect(field).toBeFocused();
  await field.fill('Keep the old button');
  await tell.getByRole('button', { name: 'Save' }).click();
  await expect(tell).toContainText('Keep the old button');

  const words = await takeWords(yw.url, yw.adminToken, RUN);
  expect(words.text).toBe('Keep the old button');
  await sendSteps(yw.url, yw.adminToken, RUN, 3, [{ kind: 'told', text: { start: 'Keep the old button' } }]);
  await expect(tell).toContainText('The agent is given it now.');
  await expect(tell.getByRole('button')).toHaveCount(0);

  await heardWords(yw.url, yw.adminToken, RUN, words.key);
  await expect(field).toBeVisible();
  await expect(steps(page).locator('.entry').filter({ hasText: 'You said' })).toContainText('Keep the old button');

  await report({ state: 'waiting_for_answer' });
  await expect(tell).toHaveCount(0);

  await report({ state: 'waiting_for_person' });
  await field.fill('And the label');
  await field.press('ControlOrMeta+Enter');
  await expect(tell).toContainText('The agent hears it once you have the run go on.');
  await tell.getByRole('button', { name: 'Have it go on…' }).click();
  const form = page.getByRole('dialog', { name: /go on$/ });
  await expect(form).toContainText('what you told it, or with the review or the return you asked for, in the same pull request');

  await releaseItem(yw.url, yw.adminToken, seeded.queued);
  await claimFrom(yw.url, yw.adminToken, seeded.queued, 'alice-laptop');
  await expect(form).toContainText('That run is over, or it has no claim on the item any more.');
  await page.keyboard.press('Escape');
  await expect(tell).toContainText('The run has no claim on the item any more, so its agent does not hear this.');
  await tell.getByRole('button', { name: 'Put it away' }).click();
  await expect(tell).toHaveCount(0);
});

test('what is being typed when other words come from elsewhere stays in sight, and goes with them', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  await report({ state: 'implementing' });
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [STARTED]);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`);
  const tell = page.getByRole('group', { name: 'Tell the agent' });
  const field = tell.getByRole('textbox', { name: 'Tell the agent something' });
  await field.fill('And the label.\nIn both places.');
  await sayToRun(yw.url, yw.adminToken, RUN, 'w-1', 'Keep the button.');
  await sendSteps(yw.url, yw.adminToken, RUN, 2, [said('I replace the button')]);
  await expect(field).toHaveCount(0);
  await expect(tell).toContainText('Keep the button.');
  await expect(tell).toContainText('And the label.');
  await expect(tell).toBeFocused();

  await tell.getByRole('button', { name: 'Change it' }).click();
  await expect(field).toHaveValue('Keep the button.\n\nAnd the label.\nIn both places.');
  await tell.getByRole('button', { name: 'Save' }).click();
  await expect(field).toHaveCount(0);
  await expect(tell).not.toContainText('not sent');
  expect((await takeWords(yw.url, yw.adminToken, RUN)).text).toBe('Keep the button.\n\nAnd the label.\nIn both places.');

  await sendSteps(yw.url, yw.adminToken, RUN, 3, [said('I read it')]);
  await expect(tell).toContainText('The agent is given it now.');
  await heardWords(yw.url, yw.adminToken, RUN, (await takeWords(yw.url, yw.adminToken, RUN)).key);
  await expect(field).toHaveValue('');
  await field.fill('One more thing.');
  await report({ state: 'failed' });
  await expect(tell).toContainText('One more thing.');
  await expect(tell).toContainText('The run ended before this was sent.');
  await tell.getByRole('button', { name: 'Put it away' }).click();
  await expect(tell).toHaveCount(0);
});

test('a change that is being typed outlives a server that does not answer, and other words that come first', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  await report({ state: 'implementing' });
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [STARTED, ...['One', 'Two', 'Three'].map((step) => said(step))]);
  await sayToRun(yw.url, yw.adminToken, RUN, 'w-1', 'Keep the button.');
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`);
  const tell = page.getByRole('group', { name: 'Tell the agent' });
  const field = tell.getByRole('textbox', { name: 'Tell the agent something' });
  await tell.getByRole('button', { name: 'Change it' }).click();
  await field.fill('Keep the old button.');
  await page.reload();
  await expect(field, 'a change goes on where it was left').toHaveValue('Keep the old button.');
  await expect(tell.getByRole('button', { name: 'Save' })).toBeVisible();

  const reads = `**/ui/api/runs/${RUN}/steps**`;
  await page.route(reads, (route) => route.abort());
  await page.waitForEvent('requestfailed', (request) => request.url().includes(`/runs/${RUN}/steps`));
  const unread = page.getByRole('alert').filter({ hasText: 'New steps could not be read.' });
  await expect(unread).toBeVisible();
  await expect(field).toHaveValue('Keep the old button.');
  await expect(tell.getByRole('button', { name: 'Save' })).toBeVisible();
  await page.unroute(reads);

  await sayToRun(yw.url, yw.adminToken, RUN, 'w-2', 'Leave the label.', 'w-1');
  await unread.getByRole('button', { name: 'Read them again' }).click();
  await expect(field).toHaveCount(0);
  await expect(tell).toContainText('Leave the label.');
  await expect(tell).toContainText('Keep the old button.');
  await tell.getByRole('button', { name: 'Change it' }).click();
  await expect(field).toHaveValue('Leave the label.\n\nKeep the old button.');
  await tell.getByRole('button', { name: 'Save' }).click();
  await expect(field).toHaveCount(0);

  await tell.getByRole('button', { name: 'Change it' }).click();
  await field.fill('Leave both labels.');
  await report({ state: 'waiting_for_answer' });
  await expect(tell).toContainText('It hears this once it has your answer.');
  await expect(field).toHaveCount(0);
  await expect(tell).toContainText('Leave both labels.');
  await expect(tell).toContainText('It is back in the form once the agent has its answer.');
  await expect(tell.getByRole('button', { name: 'Change it' })).toHaveCount(0);
  const find = page.getByLabel('Find in the steps');
  await find.focus();
  await report({ state: 'implementing' });
  await expect(field).toHaveValue('Leave both labels.');
  await expect(find).toBeFocused();
  await field.focus();
  await report({ state: 'waiting_for_answer' });
  await expect(tell).toBeFocused();
  await report({ state: 'implementing' });
  await expect(field).toBeFocused();
  await tell.getByRole('button', { name: 'Cancel' }).click();
  await report({ state: 'waiting_for_answer' });
  await tell.getByRole('button', { name: 'Take it back' }).click();
  await expect(tell).toHaveCount(0);
});

/** Whether a picture came. @param {import('@playwright/test').Locator} picture */
const isDrawn = (picture) => picture.evaluate((image) => image instanceof HTMLImageElement && image.naturalWidth > 0);

test('pictures go to the agent with words and not without them, and are there after a reload', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  await report({ state: 'implementing' });
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [STARTED]);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`);
  const tell = page.getByRole('group', { name: 'Tell the agent' });
  const field = tell.getByRole('textbox', { name: 'Tell the agent something' });
  const rows = tell.locator('.pending li');
  expect(await give(field, 'paste', { files: ['cart.png'] })).toBe(true);
  await expect(rows).toHaveText([/cart\.png.*waits to be sent/]);

  await field.press('ControlOrMeta+Enter');
  expect(await field.evaluate((area) => area instanceof HTMLTextAreaElement && area.validity.valueMissing)).toBe(true);
  await expect(field).toBeFocused();
  await expect(rows).toHaveText([/cart\.png.*waits to be sent/]);

  await tell.locator('input[type="file"]').setInputFiles({ name: 'total.png', mimeType: 'image/png', buffer: Buffer.from('no picture') });
  await field.fill('Like this.');
  await tell.getByRole('button', { name: 'Tell it' }).click();
  await expect(tell.getByRole('alert')).toContainText('total.png did not reach the server, so nothing is sent.');
  await expect(rows).toHaveText([/cart\.png/, /total\.png.*not a PNG, JPEG, GIF or WebP picture/]);
  await expect(field).toHaveValue('Like this.');

  await tell.getByRole('button', { name: 'Take total.png away' }).click();
  await tell.getByRole('button', { name: 'Tell it' }).click();
  await expect(tell.getByRole('button', { name: 'Change it' })).toBeVisible();
  await page.reload();
  await expect(tell).toContainText('Like this.');
  await expect.poll(() => isDrawn(tell.getByRole('img', { name: 'cart.png' }))).toBe(true);
  await expect(tell.getByRole('img')).toHaveCount(1);

  await sendSteps(yw.url, yw.adminToken, RUN, 2, [
    { kind: 'told', text: { start: 'Like this.' }, pictures: [{ key: 'p-0', name: 'gone.png', kind: 'png', size: 9 }] },
  ]);
  await expect(steps(page).locator('.entry').filter({ hasText: 'You said' }), 'one that is not kept any more is named').toContainText('gone.png');
});

test('a picture is taken out of words that wait only once that is saved, and an old yw is what they wait for until then', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  await report({ state: 'implementing' });
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [STARTED]);
  await sendWordPicture(yw.url, yw.adminToken, RUN, 'p-1', 'cart.png', DOT);
  await sayToRun(yw.url, yw.adminToken, RUN, 'w-1', 'Like this.', undefined, ['p-1']);
  expect(await oldYwComes(yw.url, yw.adminToken, RUN)).toBe(false);

  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`);
  const tell = page.getByRole('group', { name: 'Tell the agent' });
  const picture = tell.getByRole('img', { name: 'cart.png' });
  await expect(tell).toContainText('too old to take pictures, so the agent has not heard this.');
  await expect(tell, 'the run at work stays on the old yw').toContainText('Once the pull request waits for you, have it go on');
  await expect(tell).toContainText('yw self-update');

  const change = tell.getByRole('button', { name: 'Change it' });
  const takeAway = tell.getByRole('button', { name: 'Take cart.png away' });
  await change.click();
  await takeAway.click();
  await expect(takeAway).toHaveCount(0);
  await sendSteps(yw.url, yw.adminToken, RUN, 2, [said('I go on')]);
  await expect(steps(page)).toContainText('I go on');
  await expect(takeAway, 'the picture stays out while the page reads what is new').toHaveCount(0);
  await page.reload();
  await expect(tell.getByRole('button', { name: 'Save' }), 'the change goes on where it was left').toBeVisible();
  await expect(takeAway).toHaveCount(0);
  await tell.getByRole('button', { name: 'Cancel' }).click();
  await expect.poll(() => isDrawn(picture)).toBe(true);

  await change.click();
  await takeAway.click();
  await tell.getByRole('button', { name: 'Save' }).click();
  await expect(tell).toContainText('The agent hears it when it is done with what it does now.');
  await expect(tell).toContainText('Like this.');
  await expect(picture).toHaveCount(0);
});

/** The talk of a run that works with the usual agent of its machine. @param {object} [over] */
const talks = (over = {}) => ({ number: 1, program: 'Some Agent', model: 'large', began_at: '2026-03-02T09:05:00Z', ...over });

/** What a yw can be asked for that knows of sessions. */
const TAKES = ['new_session', 'agents'];

/** Agents a machine can start. @param {string} program @param {string} model */
const ready = (program, model) => ({ ready: { implementer: { program, model }, reviewer: { ready: { program: 'Other Agent' } } } });

test('words ask for other agents and a new session, which shows while they wait and is changed with them', async ({ page, yw }) => {
  const { url, adminToken: token } = yw;
  const seeded = await seedWidgets(yw);
  const says = { usual: ready('Some Agent', 'large'), profiles: { fast: ready('Some Agent', 'small'), careful: ready('Other Agent', 'large') } };
  const silence = await keepsAsking(async () => {
    await hearAll(url, token, CHECKOUT, MACHINE, { agents: says });
  });
  const report = await startRun(url, token, seeded.queued, MACHINE.host, RUN);
  const standing = { state: 'implementing', machine: MACHINE };
  await report({ ...standing, sessions: { current: 1, list: [talks()], takes: TAKES } });
  await sendSteps(url, token, RUN, 1, [STARTED]);
  await signIn(page, url, token);
  await page.goto(`${url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`);
  const tell = page.getByRole('group', { name: 'Tell the agent' });
  await tell.getByRole('textbox', { name: 'Tell the agent something' }).fill('Try it the other way.');
  await tell.getByRole('button', { name: 'Same agent, same session' }).click();
  const which = tell.getByRole('group', { name: 'Which agent goes on' });
  const anew = tell.getByRole('checkbox', { name: 'In a new session' });
  await which.getByRole('radio', { name: 'careful' }).check();
  await expect(anew).toBeChecked();
  await expect(anew).toBeDisabled();
  await expect(tell).toContainText('Another program cannot go on with this session');
  await which.getByRole('radio', { name: 'fast' }).check();
  await expect(anew).not.toBeChecked();
  await anew.check();
  await tell.getByRole('button', { name: 'Agents called fast, new session' }).click();
  await expect(which).toHaveCount(0);
  await tell.getByRole('button', { name: 'Tell it' }).click();
  await expect(tell).toContainText('In a new session, with the agents called fast.');
  const words = await seeWords(url, token, RUN);
  expect(words.wish).toEqual({ new_session: true, agents: { profile: 'fast' } });

  Reflect.deleteProperty(says.profiles, 'fast');
  await report({ ...standing, sessions: { current: 1, list: [talks()], takes: TAKES, put_off: { key: words.key, why: 'no_agents' } } });
  await expect(tell).toContainText('This machine has no agents called “fast” any more. Choose others, or take it back.');
  await tell.getByRole('button', { name: 'Change it' }).click();
  await tell.getByRole('button', { name: 'Agents called fast, new session' }).click();
  await which.getByRole('radio', { name: 'The same agent' }).check();
  await page.reload();
  await expect(tell.getByRole('button', { name: 'Same agent, new session' }), 'the change goes on where it was left').toBeVisible();
  await tell.getByRole('button', { name: 'Save' }).click();
  await expect(tell).toContainText('In a new session.');
  await expect(tell).toContainText('The agent hears it when it is done with what it does now.');
  const { key, text, wish } = await takeWords(url, token, RUN);
  expect({ text, wish }).toEqual({ text: 'Try it the other way.', wish: { new_session: true } });

  await sendSteps(url, token, RUN, 2, [{ kind: 'told', text: { start: text }, wish }]);
  await heardWords(url, token, RUN, key);
  await expect(steps(page).locator('.entry').filter({ hasText: 'You said' })).toContainText('In a new session.');
  await expect(tell.getByRole('button', { name: 'Same agent, same session' }), 'the next words ask for nothing').toBeVisible();
  await silence();
});

test('a talk that fills up is said to, and the way to a new session leads to the form, where the yw can do it', async ({ page, yw }) => {
  const { url, adminToken: token } = yw;
  const seeded = await seedWidgets(yw);
  const report = await startRun(url, token, seeded.queued, MACHINE.host, RUN);
  const list = [talks({ context: { used: 850_000, window: 1_000_000 } })];
  await report({ state: 'implementing', machine: MACHINE, sessions: { current: 1, list } });
  await sendSteps(url, token, RUN, 1, [STARTED]);
  await signIn(page, url, token);
  await page.goto(`${url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`);
  const tell = page.getByRole('group', { name: 'Tell the agent' });
  const field = tell.getByRole('textbox', { name: 'Tell the agent something' });
  const begin = page.getByRole('button', { name: 'Start a new session' });
  await expect(page.locator('.session__spent')).toContainText('85% of 1M tokens');
  await expect(field).toBeVisible();
  await expect(begin).toHaveCount(0);
  await expect(tell.getByRole('button', { name: /session/ })).toHaveCount(0);

  await report({ state: 'checking', machine: MACHINE, sessions: { current: 1, list, takes: TAKES } });
  await begin.click();
  await expect(field).toBeFocused();
  await expect(tell.getByRole('checkbox', { name: 'In a new session' })).toBeChecked();
  await expect(tell).toContainText('alice-laptop does not listen, so no other agent can be chosen.');
  await field.fill('Go on with the label.');
  await field.press('ControlOrMeta+Enter');
  await expect(tell).toContainText('In a new session.');
  await expect(begin).toHaveCount(0);
});

/** What a yw can be asked for that knows of reviews. */
const TAKES_REVIEWS = [...TAKES, 'review'];

/** What a reviewer found in `src/round.rs`. @param {number} line @param {string} text */
const finding = (line, text) => ({ path: 'src/round.rs', line, text: { start: text } });

test('another agent is asked for a review from the keyboard once the pull request waits, and what it found is among the steps', async ({ page, yw }) => {
  const { url, adminToken: token } = yw;
  const seeded = await seedWidgets(yw);
  const usual = ready('Some Agent', 'large');
  const alone = { ready: { implementer: { program: 'Some Agent' }, reviewer: 'unneeded' } };
  /** @type {{ id: number, kind: string }[]} */
  let orders = [];
  const silence = await keepsAsking(async () => {
    orders = (await hearAll(url, token, CHECKOUT, MACHINE, { agents: { usual, profiles: { careful: usual, fast: alone } } })).waiting;
  });
  const report = await startRun(url, token, seeded.queued, MACHINE.host, RUN);
  const standing = { machine: MACHINE, spending: { ...SPENDING, cost_micros: { taken: 1_420_000, limit: 10_000_000 } }, sessions: { current: 1, list: [talks()], takes: TAKES_REVIEWS } };
  await report({ ...standing, state: 'implementing' });
  await sendSteps(url, token, RUN, 1, [STARTED]);
  await signIn(page, url, token);
  await page.goto(`${url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`);
  const tell = page.getByRole('group', { name: 'Tell the agent' });
  const ask = tell.getByRole('button', { name: 'Ask for a review…' });
  await expect(tell).toContainText('You can ask for a review once the pull request waits for you.');
  await expect(ask).toHaveCount(0);

  await report({ ...standing, state: 'waiting_for_person' });
  await ask.press('Enter');
  const form = page.getByRole('dialog', { name: 'Ask for a review of widgets#3' });
  const who = form.getByRole('group', { name: 'Who looks' });
  await expect(who.getByRole('radio', { name: 'As the machine is set' })).toBeFocused();
  await expect(who.getByRole('radio', { name: 'fast' })).toBeDisabled();
  await expect(form).toContainText('The run has 1 h 19 min and $8.58 left.');
  await page.keyboard.press('Escape');
  await expect(ask, 'the focus is back where it was').toBeFocused();

  await page.keyboard.press('Enter');
  await expect(who.getByRole('radio', { name: 'As the machine is set' })).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await expect(who.getByRole('radio', { name: 'careful' })).toBeChecked();
  await page.keyboard.press('Tab');
  await expect(form.getByRole('textbox', { name: 'What to look at' })).toBeFocused();
  await page.keyboard.press('ControlOrMeta+A');
  await page.keyboard.type('Are the totals right?');
  await page.route('**/ui/api/run-orders', (route) => route.fulfill({ status: 409, json: { error: { code: 'nobody_listens', message: 'alice-laptop does not listen' } } }), { times: 1 });
  await page.keyboard.press('ControlOrMeta+Enter');
  await expect(form.getByRole('alert')).toContainText('alice-laptop does not listen');
  await expect(form).toContainText('Your request is there, and the run did not go on yet.');
  await expect(form.getByRole('textbox')).toHaveCount(0);
  await expect(form.getByRole('button', { name: 'Have it go on' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(form).toHaveCount(0);
  await expect(tell, 'the button is gone, and the focus stays beside it').toBeFocused();
  await expect(tell).toContainText('You asked for a review');
  await expect(tell).toContainText('By the reviewer of the agents called careful.');
  await expect(tell.getByRole('button', { name: 'Take it back' })).toBeVisible();
  await expect(tell.getByRole('button', { name: 'Change it' })).toHaveCount(0);

  await expect.poll(() => orders.map(({ kind }) => kind)).toEqual(['resume']);
  const order = orders[0]?.id ?? 0;
  await takeOrder(url, token, order, CHECKOUT);
  const { key, text, wish } = await takeWords(url, token, RUN);
  expect({ text, wish }).toEqual({ text: 'Are the totals right?', wish: { to: 'reviewer', agents: { profile: 'careful' } } });
  await endOrder(url, token, order, CHECKOUT);
  await report({ ...standing, state: 'reviewing' });
  await sendSteps(url, token, RUN, 2, [{ kind: 'told', text: { start: text }, wish }]);
  await heardWords(url, token, RUN, key);
  await expect(tell).toContainText('You can ask for a review once the pull request waits for you.');

  await sendSteps(url, token, RUN, 3, [
    { ...said('One thing'), review: { decision: 'revise', findings: [finding(12, 'It rounds twice.')], on_request: { unshown: true } } },
    { kind: 'not_reviewed', why: 'limit' },
  ]);
  await report({ ...standing, state: 'waiting_for_person' });
  const review = steps(page).locator('.entry').filter({ hasText: 'Review you asked for' });
  await expect(review.first()).toContainText('By the reviewer of the agents called careful.');
  await expect(review.first()).toContainText('It covers work that the pull request does not show yet.');
  await expect(review.first()).toContainText('It rounds twice.');
  await expect(review.last()).toContainText('It reached a limit');
  await review.last().getByRole('button', { name: 'Ask again…' }).click();
  await expect(form).toBeVisible();
  await silence();
});

/** A turn of a run in its first session. @param {number} number @param {object} [over] */
const ended = (number, over = {}) => ({ number, session: 1, at: `2026-03-02T10:0${number}:00Z`, files: 'can', ...over });

/** What a yw can be asked for that knows how to go back. */
const TAKES_BACK = [...TAKES_REVIEWS, 'back'];

test('a run is sent back to an earlier answer from the keyboard, with its files, and what waits says where to', async ({ page, yw }) => {
  const { url, adminToken: token } = yw;
  const seeded = await seedWidgets(yw);
  /** @type {{ id: number, kind: string }[]} */
  let orders = [];
  const silence = await keepsAsking(async () => {
    orders = (await hearAll(url, token, CHECKOUT, MACHINE)).waiting;
  });
  const report = await startRun(url, token, seeded.queued, MACHINE.host, RUN);
  /** @param {readonly object[]} turns */
  const standing = (turns) => ({ state: 'waiting_for_person', machine: MACHINE, sessions: { current: 1, list: [talks()], takes: TAKES_BACK, turns } });
  const turns = [ended(1), ended(2), ended(3)];
  await report(standing(turns));
  await sendSteps(url, token, RUN, 1, [
    STARTED, { ...said('Both are rounded once.'), turn: 1 }, { kind: 'told', text: { start: 'Round up' } }, { ...said('I round up.'), turn: 2 }, { ...said('And the label.'), turn: 3 },
  ]);
  await signIn(page, url, token);
  await page.goto(`${url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`);
  const from = steps(page).getByRole('button', { name: 'Go on from here…' });
  await expect(from, 'the last answer needs no such way').toHaveCount(2);
  await from.first().press('Enter');
  const form = page.getByRole('dialog', { name: 'Go back in the run of widgets#3' });
  const field = form.getByRole('textbox', { name: 'What to do instead' });
  await expect(field).toBeFocused();
  await expect(form).toContainText('“Both are rounded once.”');
  await expect(form).toContainText('2 later answers of the agent are set aside.');
  await page.keyboard.press('Escape');
  await expect(from.first(), 'the focus is back where it was').toBeFocused();

  await page.keyboard.press('Enter');
  await page.keyboard.type('Round down.');
  await page.keyboard.press('Tab');
  await expect(form.getByRole('checkbox', { name: 'Bring the files back too' })).toBeFocused();
  await expect(form).toContainText('The files stay as they are now');
  await page.keyboard.press('Space');
  await expect(form).toContainText('The files become again what they were there.');
  await expect(form).not.toContainText('The files stay as they are now');

  const send = form.getByRole('button', { name: 'Go back' });
  await report(standing([ended(2), ended(3)]));
  await expect(form).toContainText('The run does not name this place any more');
  await expect(send).toHaveAttribute('aria-disabled', 'true');
  await expect(field, 'what was typed stays').toHaveValue('Round down.');
  await report(standing(turns));
  await expect(send).not.toHaveAttribute('aria-disabled', 'true');

  await page.keyboard.press('Tab');
  await page.keyboard.press('Tab');
  await expect(send, 'after the button that puts it away').toBeFocused();
  await page.keyboard.press('Enter');
  await expect(form).toHaveCount(0);
  const tell = page.getByRole('group', { name: 'Tell the agent' });
  await expect(tell, 'the button is gone, and the focus is beside what waits').toBeFocused();
  await expect(from).toHaveCount(0);
  await expect(tell).toContainText(/Going back to the answer of .*“Both are rounded once\.”, with its files\./);
  await expect.poll(() => orders.map(({ kind }) => kind)).toEqual(['resume']);

  await tell.getByRole('button', { name: 'Change it' }).click();
  await expect(tell.getByRole('button', { name: /session/ }), 'no other wish goes with a return').toHaveCount(0);
  await tell.getByRole('textbox').fill('Round it down.');
  await tell.getByRole('button', { name: 'Save' }).click();
  await expect(tell).toContainText('Round it down.');
  await expect(tell).toContainText('with its files.');
  const { text, wish } = await seeWords(url, token, RUN);
  expect({ text, wish }).toEqual({ text: 'Round it down.', wish: { back: { turn: 1, files: true } } });
  await silence();
});

test('after a run went back its later answers are marked as set aside, and it goes to where it was before in the same way', async ({ page, yw }) => {
  const { url, adminToken: token } = yw;
  const seeded = await seedWidgets(yw);
  const report = await startRun(url, token, seeded.queued, MACHINE.host, RUN);
  const left = { left_talk: true, left_work: true };
  await report({
    state: 'checking',
    machine: MACHINE,
    sessions: {
      current: 2,
      list: [talks(), talks({ number: 2 })],
      takes: TAKES_BACK,
      turns: [ended(1), ended(2, left), ended(4, { session: 2 })],
      returns: [{ number: 1, at: '2026-03-02T10:03:00Z', to: { turn: 1 }, files: true, files_before: 'others_came_in' }],
    },
  });
  const back = { turn: 1, files: true };
  await sendSteps(url, token, RUN, 1, [
    { ...STARTED, session: 1 },
    { ...said('Both are rounded once.'), turn: 1, session: 1 },
    { ...ran('c-1', 'cargo test'), session: 1 },
    { ...said('I round up.'), turn: 2, session: 1 },
    { kind: 'told', text: { start: 'Round down.' }, wish: { back }, session: 2 },
    { kind: 'went_back', return: 1, to: { turn: 1 }, files: 'brought', reply: { start: 'Both are rounded once.' }, session: 2 },
    { ...said('I round down.'), turn: 4, session: 2 },
  ]);
  await signIn(page, url, token);
  await page.goto(`${url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`);
  const mark = steps(page).getByText('Set aside: the agent goes on without this');
  await expect(mark).toHaveCount(1);
  /** The colour of a step, by a text in it. @param {string} text */
  const colour = (text) => steps(page).locator('.step').filter({ hasText: text }).last().evaluate((step) => getComputedStyle(step).color);
  const aside = await colour('I round up.');
  expect(await colour('cargo test')).toBe(aside);
  expect(await colour('I round down.')).not.toBe(aside);
  const top = async (/** @type {import('@playwright/test').Locator} */ one) => (await one.boundingBox())?.y ?? 0;
  expect(await top(mark)).toBeLessThan(await top(steps(page).getByText('cargo test')));
  expect(await top(mark)).toBeGreaterThan(await top(steps(page).getByText('Both are rounded once.').first()));

  const row = steps(page).locator('.entry').filter({ hasText: 'You went back to an earlier answer' });
  await expect(row).toContainText('“Both are rounded once.”');
  await expect(row).toContainText('With its files.');
  await row.getByRole('button', { name: 'Go to where it was before' }).click();
  const form = page.getByRole('dialog', { name: 'Go back in the run of widgets#3' });
  const files = form.getByRole('checkbox', { name: 'Bring the files back too' });
  await expect(files).toBeDisabled();
  await expect(form).toContainText('Work of others came into the branch since, or its base was written anew.');
  await expect(form).toContainText('The run goes back once it is done with what it does now.');
  await form.getByRole('textbox', { name: 'What to do instead' }).fill('Round up after all.');
  await form.getByRole('button', { name: 'Go back' }).click();
  await expect(form).toHaveCount(0);
  const tell = page.getByRole('group', { name: 'Tell the agent' });
  await expect(tell).toContainText('Going back to where it was before');
  const { text, wish } = await seeWords(url, token, RUN);
  expect({ text, wish }).toEqual({ text: 'Round up after all.', wish: { back: { return: 1, files: false } } });

  await tell.getByRole('button', { name: 'Take it back' }).click();
  await expect(tell).not.toContainText('Going back to');
  await page.goto(`${url}/ui/kanban/items/${seeded.queued}/runs/${RUN}/sessions/1`);
  const from = steps(page).getByRole('button', { name: 'Go on from here…' });
  await from.first().press('Enter');
  await page.keyboard.type('Round to even.');
  await form.getByRole('button', { name: 'Go back' }).press('Enter');
  await expect(from, 'one thing waits already').toHaveCount(0);
  await expect(page.locator('.tell'), 'the focus stays beside where the agent hears the person').toBeFocused();
});

test('findings that are ticked go into the form under what stands there, and to the agent only once the person sends them', async ({ page, yw }) => {
  const { url, adminToken: token } = yw;
  const seeded = await seedWidgets(yw);
  const report = await startRun(url, token, seeded.queued, MACHINE.host, RUN);
  await report({ state: 'reviewing', machine: MACHINE });
  const found = { decision: 'revise', findings: [finding(12, 'It rounds twice.'), finding(40, 'Nobody reads this.'), finding(7, 'The name lies.')] };
  await sendSteps(url, token, RUN, 1, [STARTED, { ...said('Three things'), review: found }]);
  await signIn(page, url, token);
  await page.goto(`${url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`);
  const tell = page.getByRole('group', { name: 'Tell the agent' });
  const field = tell.getByRole('textbox', { name: 'Tell the agent something' });
  const bar = page.getByRole('group', { name: 'Findings for the agent' });
  /** What the page sent to be said. @type {string[]} */
  const sent = [];
  page.on('request', (request) => {
    if (request.method() === 'PUT' && request.url().endsWith(`/runs/${RUN}/words`)) {
      sent.push(request.method());
    }
  });
  /** @param {number} line */
  const tick = (line) => steps(page).getByRole('checkbox', { name: `src/round.rs, line ${line}`, exact: true });
  await field.fill('Keep the button.');
  await expect(steps(page).getByRole('checkbox'), 'nothing is ticked while the run is at work').toHaveCount(0);

  await report({ state: 'waiting_for_person', machine: MACHINE });
  await tick(7).check();
  await tick(12).check();
  await expect(bar).toContainText('2 findings');
  await bar.getByRole('button', { name: 'Send to the agent…' }).click();
  const both = 'Keep the button.\n\nsrc/round.rs, line 12\nIt rounds twice.\n\nsrc/round.rs, line 7\nThe name lies.';
  await expect(field).toHaveValue(`${both}\n\n`);
  await expect(field).toBeFocused();
  await expect(bar).toHaveCount(0);
  await expect(tick(12)).not.toBeChecked();
  expect(sent, 'nothing is sent yet').toEqual([]);

  await page.keyboard.type('Leave the rest.');
  await page.keyboard.press('ControlOrMeta+Enter');
  await expect(tell).toContainText('The agent hears it once you have the run go on.');
  expect((await seeWords(url, token, RUN)).text).toBe(`${both}\n\nLeave the rest.`);
  expect(sent).toHaveLength(1);

  await tick(40).check();
  await bar.getByRole('button', { name: 'Send to the agent…' }).click();
  await expect(field, 'what waits is changed').toHaveValue(`${both}\n\nLeave the rest.\n\nsrc/round.rs, line 40\nNobody reads this.\n\n`);
  await expect(field).toBeFocused();
  await expect(tell.getByRole('button', { name: 'Save' })).toBeVisible();
  expect((await seeWords(url, token, RUN)).text).toBe(`${both}\n\nLeave the rest.`);
});

test('the person goes between their own words in a long talk', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  await report({ state: 'implementing' });
  const long = Array.from({ length: 60 }, (_, at) => said(`Line ${at}`));
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [
    STARTED, ...long.slice(0, 30), { kind: 'told', text: { start: 'Keep the button' } }, ...long.slice(30), { kind: 'told', text: { start: 'And its label' } }, said('Both stay'),
  ]);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`);
  const ways = page.getByRole('group', { name: 'What you said' });
  const first = steps(page).getByText('Keep the button');
  const last = steps(page).getByText('And its label');
  await expect(last).toBeInViewport();
  await expect(ways).toContainText('You said 2');

  await ways.getByRole('button', { name: 'What you said before' }).click();
  await expect(first).toBeInViewport();
  await expect(last).not.toBeInViewport();
  await expect(ways).toContainText('1 of 2');
  await ways.getByRole('button', { name: 'What you said after' }).click();
  await expect(last).toBeInViewport();
  await expect(ways).toContainText('2 of 2');

  await ways.getByRole('button', { name: 'What you said after' }).click();
  await sendSteps(yw.url, yw.adminToken, RUN, 65, long.slice(0, 40));
  await expect(steps(page).getByText('Line 39').last(), 'after the last words the steps are followed').toBeInViewport();
  await expect(page.getByRole('button', { name: 'New steps below' })).toHaveCount(0);

  await page.keyboard.press('ControlOrMeta+k');
  await expect(page.getByRole('dialog', { name: 'Search, or do something' }).getByRole('option').filter({ hasText: 'Copy link' })).toHaveCount(1);
});

test('the words a person went to stay marked while older steps come before them', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  await report({ state: 'implementing' });
  const talk = Array.from({ length: 250 }, (_, at) => (at === 154 ? { kind: 'told', text: { start: 'Keep the button' } } : said(`Step number ${at + 1}.`)));
  await sendSteps(yw.url, yw.adminToken, RUN, 1, talk);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`);
  await expect(steps(page).getByText('Step number 250.')).toBeInViewport();
  await expect(steps(page).getByText('Step number 60.')).toHaveCount(0);
  await page.getByRole('group', { name: 'What you said' }).getByRole('button', { name: 'What you said before' }).click();
  await expect(steps(page).getByText('Step number 60.')).toHaveCount(1);
  await expect(steps(page).getByText('Keep the button')).toBeInViewport();
  await expect(steps(page).locator('.is-here')).toContainText('Keep the button');
});

test('a file named in a step opens what the run changed in it', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  await report({ state: 'implementing' });
  const [first, path] = ['src/billing/fees.rs', 'web/src/pay button.js'];
  /** @param {string} file */
  const edited = (file) => ({ kind: 'edited', call: null, path: file, change: 'changed', diff: { start: '@@ -1 +1 @@\n-old\n+new\n' } });
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [STARTED, edited(first), edited(path), edited('src/tried.rs'), edited('src/late.rs'), edited('src/round.rs')]);
  await signIn(page, yw.url, yw.adminToken);
  const window = `${yw.url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`;
  await page.goto(window);
  await steps(page).locator('summary').filter({ hasText: path }).click();
  await expect(steps(page).getByRole('link', { name: path })).toHaveCount(0);

  const patch = { text: `@@ -1 +1,90 @@\n-old\n${'+new\n'.repeat(90)}` };
  const files = [first, path].map((one) => ({ path: one, kind: 'changed', added: 90, removed: 1, patch }));
  await tellChanges(yw.url, yw.adminToken, RUN, '4ead'.repeat(10), files);
  await sendSteps(yw.url, yw.adminToken, RUN, 7, [said('Committed')]);
  await steps(page).getByRole('link', { name: path }).click();
  await expect(page).toHaveURL(`${window}/changes/web%2Fsrc%2Fpay%20button.js`);
  const there = page.getByRole('region', { name: path });
  await expect(there.getByRole('button').first()).toBeFocused();
  await expect(there).toBeInViewport();
  await page.reload();
  await expect(there).toBeInViewport();

  await page.goBack();
  await steps(page).locator('summary').filter({ hasText: 'src/tried.rs' }).click();
  await steps(page).getByRole('link', { name: 'src/tried.rs' }).click();
  await expect(page.getByText('What the run committed leaves src/tried.rs as it was.')).toBeVisible();

  await page.goBack();
  await tellChanges(yw.url, yw.adminToken, RUN, 'c0de'.repeat(10), [
    ...files, { path: 'src/tried.rs', kind: 'added', added: 90, removed: 0, patch }, { path: 'src/billing/late.rs', from: 'src/late.rs', kind: 'changed', added: 90, removed: 1, patch },
  ], 1);
  await sendSteps(yw.url, yw.adminToken, RUN, 8, [said('Committed again')]);
  await expect(steps(page).getByText('Committed again')).toHaveCount(1);
  await steps(page).getByRole('link', { name: 'src/tried.rs' }).click();
  await expect(page.getByRole('region', { name: 'src/tried.rs' }).getByRole('button').first(), 'also when only the newer changes hold it').toBeFocused();
  await page.goBack();
  await steps(page).locator('summary').filter({ hasText: 'src/late.rs' }).click();
  await steps(page).getByRole('link', { name: 'src/late.rs' }).click();
  await expect(page.getByRole('region', { name: 'src/billing/late.rs' }).getByRole('button').first(), 'a file that was moved is found by its old name').toBeFocused();
  await page.goBack();
  await steps(page).locator('summary').filter({ hasText: 'src/round.rs' }).click();
  await steps(page).getByRole('link', { name: 'src/round.rs' }).click();
  await expect(page.getByText('src/round.rs is not among the files named here. It may be one of those that are not.')).toBeVisible();
});

/** The row of what can be read of a run with more than one session. @param {import('@playwright/test').Page} page */
const parts = (page) => page.getByRole('navigation', { name: 'Sessions and helpers of this run' });

/** A run of two sessions, with a command and an answer of the first and one word of the second. @param {import('./server-process.js').RunningServer} yw */
async function twoSessions(yw) {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, MACHINE.host, RUN);
  const list = [
    { number: 1, program: 'Some Agent', began_at: '2026-03-02T09:05:00Z', context: { used: 410_000, window: 1_000_000 } },
    { number: 2, program: 'Some Agent', agents: 'fast', began_at: '2026-03-02T10:05:00Z' },
  ];
  await report({ state: 'implementing', machine: MACHINE, sessions: { current: 2, list } });
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [
    { ...STARTED, session: 1 },
    { ...ran('c-1', 'cargo test'), session: 1 },
    { ...answered('c-1', 'expected 3, was 2', 101), session: 1 },
    { ...HELPER[0], session: 1 },
    { ...said('It rounds the other way now'), session: 2 },
  ]);
  return `${yw.url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`;
}

test('one session of a run is read by itself at an address of its own, and is called what its member calls it', async ({ page, yw }) => {
  const run = await twoSessions(yw);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(run);
  await expect(parts(page).getByRole('link'), 'a helper goes with the session it was started in').toHaveText([
    /^All/, /^Session 1/, /^Session 2.*fast.*At work/, /^Find where a total is rounded.*Did not finish/,
  ]);
  await expect(steps(page)).toContainText('It rounds the other way now');
  await steps(page).locator('summary').filter({ hasText: 'cargo test' }).click();
  await expect(steps(page)).toContainText('expected 3, was 2');

  await parts(page).getByRole('link', { name: /^Session 1/ }).click();
  await expect(page).toHaveURL(`${run}/sessions/1`);
  const isFirst = async () => {
    await expect(steps(page)).toContainText('cargo test');
    await expect(steps(page)).not.toContainText('It rounds the other way now');
    await expect(parts(page).getByRole('link', { name: /^Session 1/ })).toHaveAttribute('aria-current', 'true');
  };
  await isFirst();
  await expect(steps(page), 'what was opened among all steps is open here').toContainText('expected 3, was 2');
  await expect(page.locator('.session__spent')).toContainText('41% of 1M tokens');
  await expect(page.getByRole('textbox', { name: 'Tell the agent something' })).toHaveCount(0);
  await expect(page.getByRole('link', { name: 'Session 2', exact: true }), 'the way to the session that hears the person').toHaveAttribute('href', /\/sessions\/2$/);
  await page.reload();
  await isFirst();

  /** @param {string} name */
  const callIt = async (name) => {
    await page.getByRole('button', { name: 'Name this session…' }).click();
    const form = page.getByRole('dialog', { name: 'Name this session' });
    await expect(form).toContainText('Only you see it. Without a name the session goes by its number.');
    await form.getByLabel('Name').fill(name);
    await form.getByRole('button', { name: 'Save' }).click();
    await expect(form).toHaveCount(0);
  };
  await callIt('First try');
  await expect(parts(page).getByRole('link')).toHaveText([/^All/, /^First try/, /^Session 2/, /^Find where/]);
  await callIt('');
  await expect(parts(page).getByRole('link')).toHaveText([/^All/, /^Session 1/, /^Session 2/, /^Find where/]);

  await parts(page).getByRole('link', { name: /^All/ }).click();
  await expect(page).toHaveURL(run);
  await expect(steps(page)).toContainText('It rounds the other way now');
  await expect(page.getByRole('textbox', { name: 'Tell the agent something' })).toBeVisible();
});

test('an address with a session that the run does not have says so and leads to all steps', async ({ page, yw }) => {
  const run = await twoSessions(yw);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${run}/sessions/7`);
  await expect(page.getByRole('dialog')).toContainText('This run has no session 7.');
  await page.getByRole('link', { name: 'All steps of this run' }).click();
  await expect(page).toHaveURL(run);
  await expect(steps(page)).toContainText('It rounds the other way now');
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
