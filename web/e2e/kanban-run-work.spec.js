// @ts-check
/**
 * What is done with the work of a run once its agents are through with it, in a real browser against the real
 * server; the member's machine is played by the calls it makes. The files that conflict are named in the window
 * with the two ways to settle them. A pull request goes into another branch, or the run takes on what others did to
 * it on GitHub, and what the person agrees to is what they saw. The work of a run that is over is deleted, and
 * commits that are nowhere else go only with a second word. A pull request the person has in review themselves is
 * given to agents, and another run like one is started from the list of the runs. A machine is asked no more about
 * a run that another one took the place of, and a dialog that asks one says when the session ended.
 */

import { endSessions } from './end-session.js';
import { expect, test } from './fixtures.js';
import { part } from './item-window.js';
import { endOrder, runOn, startRun, takeOrder } from './machine-api.js';
import { CHECKOUT, MACHINE, listening } from './run-machine.js';
import { signIn } from './sign-in.js';
import { HEAD, offeringStarts, pullOf } from './starts-machine.js';
import {
  CHECKOUTS,
  applySettings,
  claimItem,
  heartbeatOn,
  importItems,
  openSession,
  releaseItem,
  reportFootprint,
  startReview,
  widgetsSettings,
} from './yw-api.js';

/** @typedef {import('@playwright/test').Page} Page */
/** @typedef {import('./server-process.js').RunningServer} RunningServer */

const TITLE = 'Export orders as CSV';
const RUN = 'r-0123456789ab';
const BRANCH = 'fix/$(id)';
const TIP = 'c'.repeat(40);
const NEW = { begins_from: true };

/** @param {Page} page @param {string} name */
const dialog = (page, name) => page.getByRole('dialog', { name, exact: true });

/** @param {RunningServer} yw */
async function readyItem(yw) {
  await applySettings(yw.url, yw.adminToken, widgetsSettings());
  const [id] = await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#42', title: TITLE, priority: 1, areas_hint: ['api:billing'] }]);
  if (id === undefined) {
    throw new Error('the import made no item');
  }
  return id;
}

/** Signs alice in and opens the window of the item. @param {Page} page @param {RunningServer} yw @param {number} item */
async function openWindow(page, yw, item) {
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${item}`);
  const window = dialog(page, 'Item widgets#42');
  await expect(window.getByRole('heading', { name: TITLE })).toBeVisible();
  return window;
}

/** A pull request that a claim of alice's has in review, on a branch whose base went on. @param {RunningServer} yw @param {number} item */
async function inReview({ url, adminToken: token }, item) {
  const session = await openSession(url, token, MACHINE.host);
  const claimedAt = await claimItem(url, token, item, session);
  await heartbeatOn(url, token, session, CHECKOUTS.alice, 'api', BRANCH);
  await startReview(url, token, item, 'acme/widgets#12');
  await reportFootprint(url, token, item, {
    repo: 'api', branch: BRANCH, base: 'main', base_sha: 'abcd1234', base_at: '2026-03-01T00:00:00Z', paths: ['src/billing/export.rs'],
  });
  return claimedAt;
}

/** A run of alice's that left its pull request to her. @param {RunningServer} yw @param {number} item */
async function waitingRun(yw, item) {
  const report = runOn(yw.url, yw.adminToken, item, RUN, await inReview(yw, item));
  /** @param {import('./machine-api.js').RunStanding['drift']} [drift] */
  const waits = (drift) => report({ state: 'waiting_for_person', machine: MACHINE, ...(drift === undefined ? {} : { drift }) });
  await waits();
  return waits;
}

test('the files that conflict are named once the machine reckoned them, with commands that run nothing the branch is called', async ({ page, yw, context }) => {
  const item = await readyItem(yw);
  await waitingRun(yw, item);
  const machine = await listening(yw.url, yw.adminToken, RUN, NEW);
  machine.conflicts = { standing: 'reckoning' };
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  const branches = part(await openWindow(page, yw, item), 'Branches');
  const opens = branches.getByRole('button', { name: 'Which files conflict…' });
  await opens.click();
  await expect(branches).toContainText('Looking which files conflict with main…');
  machine.conflicts = { standing: 'in_files', files: { names: ['src/billing/export.rs', 'src/billing/totals.rs'], whole: true } };
  await expect(branches.getByRole('region', { name: 'Conflicts' }).getByRole('listitem')).toHaveText(['src/billing/export.rs', 'src/billing/totals.rs']);
  await expect(opens, 'the answer leaves the focus where it was').toBeFocused();
  await expect(opens).toHaveAttribute('aria-expanded', 'true');

  await branches.getByRole('button', { name: 'Copy' }).first().click();
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText()))
    .toBe("git fetch origin && git switch --detach 'origin/fix/$(id)' && git merge 'origin/main'");
  await branches.getByRole('region', { name: 'Conflicts' }).getByRole('button', { name: 'Bring the base in…' }).click();
  await dialog(page, 'Bring the base into the branch of widgets#42').getByRole('button', { name: 'Bring it in' }).click();
  await expect.poll(() => machine.orders).toMatchObject([{ kind: 'bring_in_base', run: RUN }]);
  await machine.stop();
});

test('the machine is asked no more which files conflict once another run took the place of the one that was asked about', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const claimedAt = await inReview(yw, item);
  const { url, adminToken: token } = yw;
  await runOn(url, token, item, RUN, claimedAt)({ state: 'waiting_for_person', machine: MACHINE });
  const machine = await listening(url, token, RUN, NEW);
  machine.conflicts = { standing: 'reckoning' };
  const opens = part(await openWindow(page, yw, item), 'Branches').getByRole('button', { name: 'Which files conflict…' });
  /** @type {string[]} */
  const asked = [];
  page.on('request', (request) => {
    if (request.method() === 'POST' && new URL(request.url()).pathname.endsWith(`/runs/${RUN}/asks`)) {
      asked.push(request.url());
    }
  });
  await opens.click();
  await expect.poll(() => asked.length, 'a machine that reckons is asked on').toBeGreaterThan(1);

  await runOn(url, token, item, 'r-ba9876543210', claimedAt)({ state: 'waiting_for_person', machine: MACHINE });
  await expect(opens, 'nothing was asked about this one').toHaveAttribute('aria-expanded', 'false');
  const before = asked.length;
  // Longer than it takes to ask, to be answered and to ask again.
  await page.waitForTimeout(4000);
  expect(asked.length).toBe(before);
  await machine.stop();
});

test('a pull request goes into another branch, and a refusal says why and lets the person try again', async ({ page, yw }) => {
  const item = await readyItem(yw);
  await waitingRun(yw, item);
  const { url, adminToken: token } = yw;
  const machine = await offeringStarts(url, token);
  const window = await openWindow(page, yw, item);
  await part(window, 'Branches').getByRole('button', { name: 'More for the branch' }).click();
  await page.getByRole('menuitem', { name: 'Change its target…' }).click();
  const form = dialog(page, 'Change the target of widgets#42');
  const target = form.getByRole('combobox', { name: 'New target' });
  await expect(target).toBeFocused();
  await expect(form.locator('datalist option')).toHaveCount(2);
  await target.fill('main');
  await expect(form.getByRole('button', { name: 'Change it' })).toHaveAccessibleDescription(/goes into main already/);
  await target.fill('release/2');
  await target.press('Enter');
  await expect(form).toHaveCount(0);
  await expect.poll(() => machine.orders).toMatchObject([{ kind: 'retarget', run: RUN, base: 'release/2' }]);
  await expect(part(window, 'Run')).toContainText('tied to its target run with the next commit');
  const order = machine.orders[0]?.id ?? 0;
  await machine.stop();
  await takeOrder(url, token, order, CHECKOUT);
  await endOrder(url, token, order, CHECKOUT, '7 commits of main would go into release/2 with it.');
  await expect(part(window, 'Run')).toContainText('7 commits of main would go into release/2 with it.');
  await part(window, 'Run').getByRole('button', { name: 'Try again…' }).click();
  await expect(target).toBeFocused();
});

test('the run takes on what was done to its pull request on GitHub, and a commit that came meanwhile is agreed to anew', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const waits = await waitingRun(yw, item);
  await waits({ target: 'release/2', head: HEAD });
  const machine = await listening(yw.url, yw.adminToken, RUN, NEW);
  const window = await openWindow(page, yw, item);
  const branches = part(window, 'Branches');
  await expect(branches).toContainText('Its pull request goes into release/2 now.');
  await branches.getByRole('button', { name: 'Go on from your commits…' }).click();
  const form = dialog(page, 'Go on from new commits of widgets#42');
  const send = form.getByRole('button', { name: 'Go on from it' });
  await expect(form).toContainText(HEAD.slice(0, 8));
  await waits({ target: 'release/2', head: TIP });
  await expect(send).toHaveAccessibleDescription(/another commit/);
  await send.press('Enter');
  await form.getByRole('button', { name: 'Agree to that one' }).click();
  await expect(form).toContainText(TIP.slice(0, 8));
  await send.click();
  await expect(form).toHaveCount(0);
  await expect.poll(() => machine.orders, 'the press before the agreement sent nothing').toMatchObject([{ kind: 'go_on_from', run: RUN, head: TIP }]);
  await machine.stop();
});

test('a target that was changed on GitHub is taken on as it is there', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const waits = await waitingRun(yw, item);
  await waits({ target: 'release/2', unpublished: true });
  const machine = await listening(yw.url, yw.adminToken, RUN, NEW);
  const branches = part(await openWindow(page, yw, item), 'Branches');
  await expect(branches.getByRole('button', { name: 'Publish the work it left…' })).toBeVisible();
  await branches.getByRole('button', { name: 'Go on with that target…' }).click();
  const form = dialog(page, 'Change the target of widgets#42');
  await expect(form.getByRole('combobox')).toHaveCount(0);
  await form.getByRole('button', { name: 'Go on with it' }).click();
  await expect.poll(() => machine.orders).toMatchObject([{ kind: 'retarget', run: RUN, base: 'release/2', moved: true }]);
  await machine.stop();
});

test('a run that is still to go back is asked for that at its branch, and for nothing else there', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const waits = await waitingRun(yw, item);
  await waits({ unpublished: true, goes_back: true });
  const machine = await listening(yw.url, yw.adminToken, RUN, NEW);
  const branches = part(await openWindow(page, yw, item), 'Branches');
  await expect(branches).toContainText('still to go back to an earlier turn');
  await expect(branches.getByRole('button')).toHaveText(['Have it go on…', 'Which files conflict…']);
  await branches.getByRole('button', { name: 'Have it go on…' }).click();
  const form = page.getByRole('dialog').filter({ hasText: 'the return you asked for' });
  await form.locator('button[type="submit"]').click();
  await expect.poll(() => machine.orders).toMatchObject([{ kind: 'resume', run: RUN }]);
  await machine.stop();
});

test('commits that are nowhere else are deleted with the work of a run only with a second word', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const report = await startRun(yw.url, yw.adminToken, item, MACHINE.host, RUN);
  await report({ state: 'stopped', machine: MACHINE });
  await releaseItem(yw.url, yw.adminToken, item);
  const machine = await listening(yw.url, yw.adminToken, RUN, NEW);
  /** @type {(string | undefined)[]} */
  const agreed = [];
  machine.onDelete = (loses) => {
    agreed.push(loses);
    return loses === undefined
      ? { standing: 'only_here', tip: TIP, commits: [{ commit: HEAD, title: 'Round <b>up</b>' }, { commit: TIP, title: 'Say why' }], more: 0 }
      : { standing: agreed.length < 4 ? 'deleting' : 'deleted' };
  };
  const window = await openWindow(page, yw, item);
  const more = window.getByRole('button', { name: `Actions for run ${RUN}` });
  await more.click();
  await page.getByRole('menuitem', { name: 'Delete its work…' }).click();
  const form = dialog(page, 'Delete the work of a run');
  await expect(form).toContainText('its local branch');
  await form.getByRole('button', { name: 'Delete its work' }).click();
  await expect(form.getByRole('listitem')).toHaveText([/Round <b>up<\/b>/, /Say why/]);
  await form.getByRole('button', { name: 'Delete these 2 commits too' }).click();
  await expect(form).toContainText('Deleting it on alice-laptop');
  await expect(form).toHaveCount(0);
  await expect(window).toContainText(`The work of ${RUN} is deleted.`);
  await expect(more).toBeFocused();
  expect(agreed).toEqual([undefined, TIP, TIP, TIP]);
  await machine.stop();
});

test('a deletion that is asked for after the session ended says that nothing was asked, and leads to signing in', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const { url, adminToken: token } = yw;
  await (await startRun(url, token, item, MACHINE.host, RUN))({ state: 'stopped', machine: MACHINE });
  await releaseItem(url, token, item);
  await signIn(page, url, token);
  await page.goto(`${url}/ui/agents?view=runs`);
  await page.getByRole('button', { name: `Actions for ${TITLE}` }).click();
  await page.getByRole('menuitem', { name: 'Delete its work…' }).click();
  const form = dialog(page, 'Delete the work of a run');
  endSessions(yw.database);
  await form.getByRole('button', { name: 'Delete its work' }).click();
  await expect(form).toContainText('Your session ended, so nothing was asked.');
  await form.getByRole('link', { name: 'Sign in' }).click();
  await expect(page).toHaveURL(new RegExp(`^${url}/ui/login`));
});

test('from the list of the runs another like one is started, and the work of one that is over is deleted', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const { url, adminToken: token } = yw;
  const report = await startRun(url, token, item, MACHINE.host, RUN);
  await report({ state: 'stopped', machine: MACHINE, began: { base: 'release/2' } });
  await releaseItem(url, token, item);
  const machine = await listening(url, token, RUN, NEW);
  machine.onDelete = () => ({ standing: 'kept', why: 'A tree holds changes that are in no commit.' });
  await signIn(page, url, token);
  await page.goto(`${url}/ui/agents?view=runs`);
  const more = page.getByRole('button', { name: `Actions for ${TITLE}` });
  await more.click();
  await page.getByRole('menuitem', { name: 'Delete its work…' }).click();
  const form = dialog(page, 'Delete the work of a run');
  await form.getByRole('button', { name: 'Delete its work' }).click();
  await expect(form).toContainText('A tree holds changes that are in no commit.');
  await form.getByRole('button', { name: 'Cancel' }).click();
  await expect(more).toBeFocused();

  await more.click();
  await page.getByRole('menuitem', { name: 'Start another like it…' }).click();
  await expect(dialog(page, 'Claim widgets#42').getByRole('textbox', { name: 'Base branch' })).toHaveValue('release/2');
  await expect(page).toHaveURL(new RegExp(`/ui/kanban/items/${item}$`));
  await machine.stop();
});

test('agents go on in the pull request that the person has in review themselves', async ({ page, yw }) => {
  const item = await readyItem(yw);
  await inReview(yw, item);
  const machine = await offeringStarts(yw.url, yw.adminToken);
  machine.pulls = [pullOf(12, 'Export the orders', { author: 'alice', is_own: true })];
  await part(await openWindow(page, yw, item), 'Pull requests').getByRole('button', { name: 'Have agents work on it…' }).click();
  const form = dialog(page, 'Claim widgets#42');
  await expect(form.getByRole('radio', { name: 'My agents' })).toBeChecked();
  await expect(form).toContainText('Export the orders');
  await form.getByRole('button', { name: 'Claim', exact: true }).click();
  await expect(form).toHaveCount(0);
  await expect.poll(() => machine.orders).toMatchObject([{ kind: 'start_from', item, from: { pull: { pr: 'acme/widgets#12', head: HEAD, way: 'go_on' } } }]);
  await machine.stop();
});
