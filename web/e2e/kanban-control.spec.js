// @ts-check
/**
 * Starting, stopping and going on with agents from the board, in a real browser against the real
 * server; the member's machine is played by the calls it makes. The form of an item gives it to the
 * machine the person chose, and to no other, and only as the person read it; what a machine refused is
 * told in the window in its own words, until it is put away. With no machine listening the form names
 * the command and the person claims the item themselves. The form leaves the focus where the person
 * put it, and an area they add decides which machine fits while it is ticked. The form of a stop names
 * the machine that does not listen and lets it go once that machine listens. A run nothing works on
 * says so, and goes on from its window. A machine that could not open a pull request is not given an
 * item until it can, and the branch the person names goes with the request. The agents a machine names
 * are chosen by their profile, and the pipeline a run follows by its name. The base is brought into the
 * branch of a run whose pull request waits. An item whose run answered waits for its person, who lifts
 * the run's hold to have it worked on again.
 */

import { expect, test } from './fixtures.js';
import { holdBack } from './hold-back.js';
import { endOrder, listenForRuns, runOn, startRun, takeOrder } from './machine-api.js';
import { expectSameDocument, markDocument } from './same-document.js';
import { signIn } from './sign-in.js';
import {
  CHECKOUTS,
  applySettings,
  attachFile,
  claimItem,
  describeItem,
  heartbeatOn,
  holdItem,
  importItems,
  openSession,
  reportFootprint,
  startReview,
  widgetsSettings,
} from './yw-api.js';

/** @typedef {import('@playwright/test').Page} Page */
/** @typedef {import('./server-process.js').RunningServer} RunningServer */

const TITLE = 'Export orders as CSV';
const RUN = 'r-0123456789ab';

const MAC = { id: '00000000000000000000000000000a11', host: 'alice-mac' };
const STUDIO = { id: '00000000000000000000000000000a12', host: 'alice-studio' };

/** The checkout on the second machine. */
const IN_STUDIO = 'a11ce001a11ce001a11ce001a11ce001';

/**
 * One item that touches `api:billing`, which nobody holds.
 * @param {RunningServer} yw
 * @returns {Promise<number>}
 */
async function readyItem(yw) {
  await applySettings(yw.url, yw.adminToken, widgetsSettings());
  const [id] = await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#42', title: TITLE, priority: 1, areas_hint: ['api:billing'] }]);
  if (id === undefined) {
    throw new Error('the import made no item');
  }
  return id;
}

/**
 * Signs alice in and opens the board, or the window of an item over it.
 * @param {Page} page
 * @param {RunningServer} yw
 * @param {number | null} [item]
 */
async function openBoard(page, yw, item = null) {
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban${item === null ? '' : `/items/${item}`}`);
  await expect(card(page)).toBeAttached();
}

/** @param {Page} page */
const card = (page) => page.getByRole('article').filter({ hasText: TITLE });

/** @param {Page} page @param {string} name */
const dialog = (page, name) => page.getByRole('dialog', { name, exact: true });

test('an item given to agents starts on the machine chosen, also one that began to listen after the board was read, and on no other', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const { url, adminToken: token } = yw;
  const nobody = page.waitForResponse('**/ui/api/run-control');
  await openBoard(page, yw, item);
  expect(await (await nobody).json()).toMatchObject({ listeners: [] });
  await markDocument(page);
  await listenForRuns(url, token, CHECKOUTS.alice, MAC);
  await listenForRuns(url, token, IN_STUDIO, STUDIO);
  await dialog(page, 'Item widgets#42').getByRole('button', { name: 'Claim it…' }).click();

  const form = dialog(page, 'Claim widgets#42');
  const send = form.getByRole('button', { name: 'Claim', exact: true });
  await expect(form.getByRole('radio', { name: 'My agents' })).toBeChecked();
  await expect(form.getByRole('radio', { name: 'My agents' })).toBeFocused();
  await expect(form.getByRole('checkbox', { name: 'api:billing' })).toBeChecked();
  await expect(form.getByRole('checkbox', { name: 'api:billing' })).toBeDisabled();
  await expect(send).toBeDisabled();
  await expect(send).toHaveAccessibleDescription('Choose a machine.');
  await form.getByRole('radio', { name: 'alice-studio · api' }).check();
  await send.dblclick();
  await expect(form).toHaveCount(0);
  await expect(dialog(page, 'Item widgets#42')).toContainText('Starts on alice-studio');

  expect(await listenForRuns(url, token, CHECKOUTS.alice, MAC)).toEqual([]);
  const waiting = await listenForRuns(url, token, IN_STUDIO, STUDIO);
  expect(waiting.map(({ kind, item: about }) => ({ kind, about }))).toEqual([{ kind: 'start', about: item }]);

  await takeOrder(url, token, waiting[0]?.id ?? 0, IN_STUDIO, RUN);
  await runOn(url, token, item, RUN)({ state: 'preparing', machine: STUDIO });
  await expect(card(page)).toContainText('Preparing');
  await expect(card(page)).not.toContainText('Starts on');
  await expectSameDocument(page);
});

test('an item changed under the open form is not given to agents before the person reads what it says now', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const { url, adminToken: token } = yw;
  await describeItem(url, token, item, 'One row for each order.');
  await attachFile(url, token, item, 'sheet.csv', '8812;49.00');
  await listenForRuns(url, token, CHECKOUTS.alice, MAC);
  await openBoard(page, yw, item);
  await dialog(page, 'Item widgets#42').getByRole('button', { name: 'Claim it…' }).click();
  const form = dialog(page, 'Claim widgets#42');
  const says = form.getByRole('region', { name: 'What your agents will work by' });
  await expect(says).toContainText('One row for each order.');
  await expect(says).toContainText('They read its file too: sheet.csv');

  await describeItem(url, token, item, 'One row for each line of an order.');
  await form.getByRole('button', { name: 'Claim', exact: true }).click();
  await expect(form.getByRole('alert')).toContainText('Somebody changed the item after this form was opened.');
  expect(await listenForRuns(url, token, CHECKOUTS.alice, MAC)).toEqual([]);
  await expect(says).toContainText('One row for each line of an order.');

  await form.getByRole('button', { name: 'Claim', exact: true }).click();
  await expect(form).toHaveCount(0);
  expect(await listenForRuns(url, token, CHECKOUTS.alice, MAC)).toHaveLength(1);
});

test('agents are given an item as it was read for the form, not as an old board shows it', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const { url, adminToken: token } = yw;
  await listenForRuns(url, token, CHECKOUTS.alice, MAC);
  await openBoard(page, yw);
  await page.route('**/ui/api/kanban', (route) => route.abort());
  await importItems(url, token, [{ ref: 'gh:acme/widgets#42', title: 'Export refunds as CSV', priority: 1, areas_hint: ['api:search'] }]);
  await card(page).getByRole('button', { name: 'Actions for widgets#42' }).click();
  await page.getByRole('menuitem', { name: 'Claim it…' }).click();

  const form = dialog(page, 'Claim widgets#42');
  await expect(form.getByRole('radio', { name: 'My agents' })).toBeChecked();
  await expect(form).toContainText('Export refunds as CSV');
  await expect(form).not.toContainText(TITLE);
  await expect(form.getByRole('checkbox', { name: 'api:search' })).toBeChecked();
  await expect(form.getByRole('checkbox', { name: 'api:billing' })).toHaveCount(0);
  await form.getByRole('button', { name: 'Claim', exact: true }).click();
  await expect.poll(() => listenForRuns(url, token, CHECKOUTS.alice, MAC)).toMatchObject([{ kind: 'start', item }]);
});

test('the form chooses without taking the focus from where the person put it, and an area they add decides the machine while it is ticked', async ({ page, yw }) => {
  const { url, adminToken: token } = yw;
  await applySettings(url, token, {
    repos: [
      { id: 'api', remote: 'https://github.com/acme/widgets', areas: [{ name: 'billing', paths: ['src/billing/**'] }] },
      { id: 'web', remote: 'https://github.com/acme/shop', areas: [{ name: 'cart', paths: ['src/cart/**'] }] },
    ],
  });
  await importItems(url, token, [{ ref: 'gh:acme/widgets#42', title: TITLE, priority: 1 }]);
  await listenForRuns(url, token, CHECKOUTS.alice, MAC);
  await openBoard(page, yw);
  const answer = await holdBack(page, '**/ui/api/run-control');
  await card(page).getByRole('button', { name: 'Actions for widgets#42' }).click();
  await page.getByRole('menuitem', { name: 'Claim it…' }).click();

  const form = dialog(page, 'Claim widgets#42');
  const send = form.getByRole('button', { name: 'Claim', exact: true });
  const add = form.getByRole('combobox', { name: 'Add an area' });
  await add.focus();
  answer();
  await expect(form.getByRole('radio', { name: 'My agents' })).toBeChecked();
  await expect(add).toBeFocused();

  await add.selectOption('web:cart');
  await expect(send).toHaveAccessibleDescription('None of your machines listens for web.');
  await form.getByRole('checkbox', { name: 'web:cart' }).uncheck();
  await expect(send).toBeEnabled();
});

test('what a machine refused is told in its own words in the window, until it is put away', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const { url, adminToken: token } = yw;
  await listenForRuns(url, token, CHECKOUTS.alice, MAC);
  await openBoard(page, yw, item);
  const window = dialog(page, 'Item widgets#42');
  await window.getByRole('button', { name: 'Claim it…' }).click();
  await dialog(page, 'Claim widgets#42').getByRole('button', { name: 'Claim', exact: true }).click();
  await expect(window).toContainText('Starts on alice-mac');

  const [waiting] = await listenForRuns(url, token, CHECKOUTS.alice, MAC);
  await takeOrder(url, token, waiting?.id ?? 0, CHECKOUTS.alice, RUN);
  await endOrder(url, token, waiting?.id ?? 0, CHECKOUTS.alice, 'The pool of worktrees is full.');
  await expect(window).toContainText('Did not start');
  await expect(window).toContainText('The pool of worktrees is full.');
  await expect(window.getByRole('button', { name: 'Try again…' })).toBeVisible();

  await window.getByRole('button', { name: 'Put away' }).click();
  await expect(window).not.toContainText('Did not start');
  await expect(window.getByRole('heading', { name: TITLE })).toBeFocused();
});

test('with no machine listening the form names the command, and the person claims the item', async ({ page, yw }) => {
  await readyItem(yw);
  await openBoard(page, yw);
  await card(page).getByRole('button', { name: 'Actions for widgets#42' }).click();
  await page.getByRole('menuitem', { name: 'Claim it…' }).click();

  const form = dialog(page, 'Claim widgets#42');
  await expect(form.getByRole('radio', { name: 'My agents' })).toBeDisabled();
  await expect(form.getByRole('group', { name: 'Who works on it' })).toHaveAccessibleDescription(/None of your machines listens.*yw run listen/);
  await expect(form.getByRole('radio', { name: 'I do' })).toBeFocused();
  await form.getByRole('button', { name: 'Claim', exact: true }).click();
  await expect(page.getByRole('region', { name: 'Working' })).toContainText(TITLE);
});

test('a run is stopped from the board once its machine listens, and until then the form says what to run there', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const { url, adminToken: token } = yw;
  const report = await startRun(url, token, item, MAC.host, RUN);
  await report({ state: 'implementing', machine: MAC });
  await openBoard(page, yw, item);
  await dialog(page, 'Item widgets#42').getByRole('button', { name: 'Stop the run…' }).click();

  const form = dialog(page, 'Stop the run of widgets#42');
  const send = form.getByRole('button', { name: 'Stop the run' });
  await expect(send).toBeDisabled();
  await expect(send).toHaveAccessibleDescription('alice-mac does not listen now.');
  await expect(form).toContainText('yw run listen');
  await expect(form).toContainText(`yw run stop ${RUN}`);

  await listenForRuns(url, token, CHECKOUTS.alice, MAC);
  await expect(send).toBeEnabled();
  await send.click();
  await expect(card(page)).toContainText('Stops…');
  const waiting = await listenForRuns(url, token, CHECKOUTS.alice, MAC);
  expect(waiting.map(({ kind, run }) => ({ kind, run }))).toEqual([{ kind: 'stop', run: RUN }]);
});

test('a run nothing works on says so, and goes on from its window', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const { url, adminToken: token } = yw;
  const report = await startRun(url, token, item, MAC.host, RUN);
  await report({ state: 'implementing', machine: MAC });
  await listenForRuns(url, token, CHECKOUTS.alice, MAC, { resting: [RUN] });
  await openBoard(page, yw);
  await expect(card(page)).toContainText('Nothing works on it now');
  await expect(card(page)).not.toContainText('Implementing');

  await page.getByRole('link', { name: TITLE }).click();
  const window = dialog(page, 'Item widgets#42');
  await expect(window.getByRole('button', { name: 'Stop the run…' })).toBeVisible();
  await window.getByRole('button', { name: 'Have it go on…' }).click();
  await dialog(page, 'Have the run of widgets#42 go on').getByRole('button', { name: 'Have it go on' }).click();
  await expect(window).toContainText('Goes on…');
  const waiting = await listenForRuns(url, token, CHECKOUTS.alice, MAC, { resting: [RUN] });
  expect(waiting.map(({ kind, run }) => ({ kind, run }))).toEqual([{ kind: 'resume', run: RUN }]);
});

test('a machine that is not signed in to the forge is given an item once it is, with the branch the person names', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const { url, adminToken: token } = yw;
  await listenForRuns(url, token, CHECKOUTS.alice, MAC, { lacks: ['forge_sign_in'] });
  await openBoard(page, yw, item);
  await dialog(page, 'Item widgets#42').getByRole('button', { name: 'Claim it…' }).click();
  const form = dialog(page, 'Claim widgets#42');
  await expect(form.getByRole('radio', { name: 'My agents' })).toBeDisabled();
  await expect(form.getByRole('group', { name: 'Who works on it' })).toHaveAccessibleDescription(/gh is not signed in.*gh auth login/);

  await listenForRuns(url, token, CHECKOUTS.alice, MAC);
  await form.getByRole('radio', { name: 'My agents' }).check();
  await form.getByText('More about its pull request').click();
  const base = form.getByRole('textbox', { name: 'Base branch' });
  await base.fill('release..2');
  await form.getByRole('button', { name: 'Claim', exact: true }).click();
  await expect(base).toHaveAccessibleDescription(/is not valid/);
  await base.fill('release/2');
  await form.getByRole('button', { name: 'Claim', exact: true }).click();
  await expect(form).toHaveCount(0);
  const waiting = await listenForRuns(url, token, CHECKOUTS.alice, MAC);
  expect(waiting.map(({ kind, base }) => ({ kind, base }))).toEqual([{ kind: 'start', base: 'release/2' }]);
});

test('an item is given to the agents of a profile, and one no run can work with is out of reach and says why', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const { url, adminToken: token } = yw;
  const reviewer = { ready: { program: 'Other Agent', effort: 'high' } };
  const ready = (/** @type {string} */ model) => ({ ready: { implementer: { program: 'Some Agent', model }, reviewer } });
  const agents = { usual: ready('example-1'), profiles: { odd: { unready: 'no agent named nobody is known' }, quick: ready('example-2') } };
  await listenForRuns(url, token, CHECKOUTS.alice, MAC, { agents });
  await openBoard(page, yw, item);
  await dialog(page, 'Item widgets#42').getByRole('button', { name: 'Claim it…' }).click();

  const which = dialog(page, 'Claim widgets#42').getByRole('group', { name: 'Which agents' });
  await expect(which.getByRole('radio', { name: 'As the machine is set Work: Some Agent · example-1 Review: Other Agent · high' })).toBeChecked();
  await expect(which.getByRole('radio', { name: 'odd No agent named nobody is known.' })).toBeDisabled();
  await which.getByRole('radio', { name: 'quick' }).check();
  await dialog(page, 'Claim widgets#42').getByRole('button', { name: 'Claim', exact: true }).click();
  await expect(dialog(page, 'Claim widgets#42')).toHaveCount(0);
  const waiting = await listenForRuns(url, token, CHECKOUTS.alice, MAC, { agents });
  expect(waiting.map(({ kind, profile }) => ({ kind, profile }))).toEqual([{ kind: 'start', profile: 'quick' }]);
});

test('a chosen profile the machine names no more gives way to the agents the machine is set to', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const { url, adminToken: token } = yw;
  const ready = { ready: { implementer: { program: 'Some Agent' }, reviewer: { ready: { program: 'Other Agent' } } } };
  await listenForRuns(url, token, CHECKOUTS.alice, MAC, { agents: { usual: ready, profiles: { quick: ready } } });
  await openBoard(page, yw, item);
  await dialog(page, 'Item widgets#42').getByRole('button', { name: 'Claim it…' }).click();
  const form = dialog(page, 'Claim widgets#42');
  const which = form.getByRole('group', { name: 'Which agents' });
  await which.getByRole('radio', { name: 'quick' }).check();

  const agents = { usual: ready };
  await listenForRuns(url, token, CHECKOUTS.alice, MAC, { agents });
  await expect(form.getByText(`${MAC.host} names no profile quick any more. Choose other agents.`)).toBeVisible();
  await which.getByRole('radio', { name: 'As the machine is set' }).check();
  await form.getByRole('button', { name: 'Claim', exact: true }).click();
  await expect(form).toHaveCount(0);
  const waiting = await listenForRuns(url, token, CHECKOUTS.alice, MAC, { agents });
  expect(waiting.map(({ kind, profile }) => ({ kind, profile: profile ?? null }))).toEqual([{ kind: 'start', profile: null }]);
});

test('an item is asked to follow a pipeline its machine names, and one that does not fit is out of reach and says why', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const { url, adminToken: token } = yw;
  const pipelines = { bug: 'unfit', feature: { fit: 'Tests, then a review' }, plan: { fit: 'A plan first' } };
  await listenForRuns(url, token, CHECKOUTS.alice, MAC, { pipelines });
  await openBoard(page, yw, item);
  await dialog(page, 'Item widgets#42').getByRole('button', { name: 'Claim it…' }).click();

  const form = dialog(page, 'Claim widgets#42');
  const which = form.getByRole('group', { name: 'Which pipeline' });
  await expect(which.getByRole('radio', { name: /^As the machine decides By the item’s label/ })).toBeChecked();
  await expect(which.getByRole('radio', { name: 'bug Its description does not fit. yw run pipelines says why on that machine.' })).toBeDisabled();
  await which.getByRole('radio', { name: 'plan A plan first' }).check();
  await form.getByRole('button', { name: 'Claim', exact: true }).click();
  await expect(form).toHaveCount(0);
  const waiting = await listenForRuns(url, token, CHECKOUTS.alice, MAC, { pipelines });
  expect(waiting.map(({ kind, pipeline }) => ({ kind, pipeline }))).toEqual([{ kind: 'start', pipeline: 'plan' }]);
});

test('a machine that cannot open pull requests is asked for a run that ends with an answer, by its pipeline', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const { url, adminToken: token } = yw;
  const signedOut = {
    lacks: ['forge_sign_in'], pipelines: { feature: { fit: 'Tests, then a review' }, research: { fit: 'An answer, and no change' } }, answer_only: ['research'],
  };
  await listenForRuns(url, token, CHECKOUTS.alice, MAC, signedOut);
  await openBoard(page, yw, item);
  await dialog(page, 'Item widgets#42').getByRole('button', { name: 'Claim it…' }).click();
  const form = dialog(page, 'Claim widgets#42');
  await expect(form.getByRole('radio', { name: 'I do' })).toBeChecked();
  await expect(form.getByText('gh auth login')).toBeVisible();
  await form.getByRole('radio', { name: 'My agents' }).check();
  await expect(form.getByRole('radio', { name: new RegExp(`${MAC.host}.*Only a run by a pipeline that ends with an answer can start there`) })).toBeChecked();

  const which = form.getByRole('group', { name: 'Which pipeline' });
  await expect(which.getByRole('radio', { name: /^feature There gh is not signed in/ })).toBeDisabled();
  await expect(form.getByText('Choose a pipeline that ends with an answer, or another machine.')).toBeVisible();
  await which.getByRole('radio', { name: 'research An answer, and no change' }).check();
  await form.getByRole('button', { name: 'Claim', exact: true }).click();
  await expect(form).toHaveCount(0);
  const waiting = await listenForRuns(url, token, CHECKOUTS.alice, MAC, signedOut);
  expect(waiting.map(({ kind, pipeline }) => ({ kind, pipeline }))).toEqual([{ kind: 'start', pipeline: 'research' }]);
});

test('an item whose run answered waits in Needs you, and lifting the run’s hold makes it ready for another run', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const { url, adminToken: token } = yw;
  await runOn(url, token, item, RUN)({ state: 'answered', machine: MAC });
  await holdItem(url, token, item, `Run ${RUN} answered: read its note.`, `answered-${RUN}`);
  await listenForRuns(url, token, CHECKOUTS.alice, MAC);
  await openBoard(page, yw);
  const waits = page.getByRole('region', { name: 'Needs you' }).getByRole('article').filter({ hasText: TITLE });
  await expect(waits).toContainText('Answered');
  await expect(waits).toContainText('alice');

  await waits.getByRole('link', { name: TITLE }).click();
  const window = dialog(page, 'Item widgets#42');
  await expect(window.getByRole('button', { name: 'Drop it…' })).toBeVisible();
  await window.getByRole('button', { name: 'Lift the hold…' }).click();
  const lift = dialog(page, 'Lift the hold of widgets#42');
  await lift.getByRole('textbox').fill('Read it.');
  await lift.getByRole('button', { name: 'Lift the hold' }).click();
  await expect(lift).toHaveCount(0);

  await expect(page.getByRole('region', { name: 'Ready' }).getByRole('article').filter({ hasText: TITLE })).toBeAttached();
  await expect(card(page)).not.toContainText('Answered');
  await window.getByRole('button', { name: 'Claim it…' }).click();
  await expect(dialog(page, 'Claim widgets#42').getByRole('radio', { name: 'My agents' })).toBeChecked();
});

test('the base is brought into the branch of a run whose pull request waits, from the branches of its item', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const { url, adminToken: token } = yw;
  const session = await openSession(url, token, MAC.host);
  const claimedAt = await claimItem(url, token, item, session);
  await heartbeatOn(url, token, session, CHECKOUTS.alice, 'api', 'alice/42-work');
  await startReview(url, token, item, 'acme/widgets#12');
  await runOn(url, token, item, RUN, claimedAt)({ state: 'waiting_for_person', machine: MAC });
  await listenForRuns(url, token, CHECKOUTS.alice, MAC);
  await openBoard(page, yw, item);
  const window = dialog(page, 'Item widgets#42');
  const branches = window.locator('section').filter({ has: page.getByRole('heading', { name: 'Branches', exact: true }) });
  await expect(branches).toContainText('was not measured yet');
  await expect(branches.getByRole('button', { name: 'Bring the base in…' })).toBeVisible();
  await reportFootprint(url, token, item, {
    repo: 'api', branch: 'alice/42-work', base: 'main', base_sha: 'abcd1234', base_at: '2026-03-01T00:00:00Z', paths: ['src/billing/export.rs'],
  });
  await branches.getByRole('listitem').filter({ hasText: 'alice/42-work' }).getByRole('button', { name: 'Bring the base in…' }).click();
  await dialog(page, 'Bring the base into the branch of widgets#42').getByRole('button', { name: 'Bring it in' }).click();
  await expect(window).toContainText('Brings the base in…');
  const waiting = await listenForRuns(url, token, CHECKOUTS.alice, MAC);
  expect(waiting.map(({ kind, run }) => ({ kind, run }))).toEqual([{ kind: 'bring_in_base', run: RUN }]);
});
