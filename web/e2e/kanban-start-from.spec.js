// @ts-check
/**
 * Where a run that is started on the board begins, in a real browser against the real server; the
 * member's machine is played by the calls it makes. A run begins from an open pull request the machine
 * lists, and from a fork only once the person agreed; what others wrote is read as plain text. What a
 * machine says late is not listed under another one. When the forge does not answer the form says so, and
 * one pull request is looked for by its number, again if need be; what is no number is never sent. A
 * machine that is too old starts a run from its base all the same. A run like one that is over is started
 * with what that one had, and what is gone is named. A start in the pull request that the person has in review
 * themselves is told of when the machine refused it, and asked for once more where it was to begin.
 */

import { expect, test } from './fixtures.js';
import { endOrder, listenForRuns, startRun, takeOrder } from './machine-api.js';
import { CHECKOUT, MACHINE } from './run-machine.js';
import { signIn } from './sign-in.js';
import { HEAD, offeringStarts, pullOf } from './starts-machine.js';
import { applySettings, claimItem, importItems, openSession, releaseItem, startReview, widgetsSettings } from './yw-api.js';

/** @typedef {import('@playwright/test').Page} Page */
/** @typedef {import('./server-process.js').RunningServer} RunningServer */

const TITLE = 'Export orders as CSV';
const RUN = 'r-0123456789ab';
const STUDIO = { id: '00000000000000000000000000000a12', host: 'alice-studio' };
const IN_STUDIO = 'a11ce001a11ce001a11ce001a11ce001';

/** @param {RunningServer} yw */
async function readyItem(yw) {
  await applySettings(yw.url, yw.adminToken, widgetsSettings());
  const [id] = await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#42', title: TITLE, priority: 1, areas_hint: ['api:billing'] }]);
  if (id === undefined) {
    throw new Error('the import made no item');
  }
  return id;
}

/** @param {Page} page @param {string} name */
const dialog = (page, name) => page.getByRole('dialog', { name, exact: true });

/** Opens the form of a claim as alice. @param {Page} page @param {RunningServer} yw @param {number} item */
async function openForm(page, yw, item) {
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${item}`);
  await dialog(page, 'Item widgets#42').getByRole('button', { name: 'Claim it…' }).click();
  const form = dialog(page, 'Claim widgets#42');
  return { form, send: form.getByRole('button', { name: 'Claim', exact: true }), pulls: form.getByRole('group', { name: 'Which pull request' }) };
}

test('a run begins from a pull request of a fork that is found in the list, once the person agreed to run its code', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const machine = await offeringStarts(yw.url, yw.adminToken);
  machine.rest = 'more';
  machine.pulls = [
    pullOf(12, 'Round <b>the bill</b> \u202Egnp.exe', { is_draft: true, is_fork: true, base: 'release/2' }),
    pullOf(13, 'Sort the orders'),
  ];
  const { form, send, pulls } = await openForm(page, yw, item);
  await form.getByRole('radio', { name: 'An open pull request' }).check();
  await expect(pulls.getByRole('radio')).toHaveCount(2);
  await expect(pulls).toContainText('Only the 2');
  const search = pulls.getByRole('searchbox');
  await search.fill('bill');
  await expect(pulls.getByRole('radio')).toHaveCount(1);
  await expect(search).toBeFocused();

  const row = pulls.getByRole('radio', { name: /^#12 Round <b>the bill<\/b> \[U\+202E\]gnp\.exe .*bob.*release\/2.*Draft.*From a fork/ });
  await row.check();
  await expect(send).toHaveAccessibleDescription('Agree first that the code of #12 runs on alice-laptop.');
  await form.getByRole('checkbox', { name: 'I agree that the code of #12 runs on alice-laptop' }).check();
  await send.click();
  await expect(form).toHaveCount(0);
  await expect.poll(() => machine.orders).toMatchObject([{
    kind: 'start_from', item, from: { pull: { pr: 'acme/widgets#12', head: HEAD, way: 'beside', agreed: { their_branch: false, fork_code: true } } },
  }]);
  await machine.stop();
});

test('what one machine says late is not listed once the person chose another', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const slow = await offeringStarts(yw.url, yw.adminToken);
  const studio = await offeringStarts(yw.url, yw.adminToken, { checkout: IN_STUDIO, machine: STUDIO });
  slow.answers = false;
  slow.pulls = [pullOf(12, 'Only on the laptop')];
  studio.pulls = [pullOf(13, 'Only in the studio')];
  const { form, pulls } = await openForm(page, yw, item);
  await form.getByRole('radio', { name: 'alice-laptop · api' }).check();
  await form.getByRole('radio', { name: 'An open pull request' }).check();
  await expect(pulls).toContainText('Looking at the pull requests on alice-laptop…');
  await form.getByRole('radio', { name: 'alice-studio · api' }).check();
  await expect(pulls).toContainText('Only in the studio');
  slow.answers = true;
  await expect.poll(() => slow.asked).toEqual(['']);
  await expect(pulls).not.toContainText('Only on the laptop');
  await expect(pulls.getByRole('radio')).toHaveCount(1);
  await slow.stop();
  await studio.stop();
});

test('while the forge does not answer the form says why, and one pull request is looked for by its number until it is there', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const machine = await offeringStarts(yw.url, yw.adminToken);
  machine.unread = 'gh is not signed in';
  const { form, send, pulls } = await openForm(page, yw, item);
  await form.getByRole('radio', { name: 'An open pull request' }).check();
  await expect(pulls).toContainText('gh is not signed in');

  const number = form.getByRole('textbox', { name: 'Or type its number' });
  await number.fill('the first one');
  await number.press('Enter');
  await expect(number).toHaveAccessibleDescription(/Write the number of a pull request/);
  await expect(form).toBeVisible();
  expect(machine.asked).toEqual(['']);

  await number.fill('12');
  await expect(number).toHaveAccessibleDescription(/gh is not signed in/);
  await expect(send).toHaveAccessibleDescription('The pull request is not read yet.');
  machine.unread = null;
  machine.pulls = [pullOf(12, 'Round the bill', { author: 'alice', is_own: true })];
  await form.getByRole('group', { name: 'Which pull request' }).getByRole('button', { name: 'Ask again' }).last().click();
  await expect(form).toContainText('Round the bill');
  await send.click();
  await expect(form).toHaveCount(0);
  await expect.poll(() => machine.orders).toMatchObject([{ kind: 'start_from', from: { pull: { pr: 'acme/widgets#12', head: HEAD, way: 'go_on' } } }]);
  await machine.stop();
});

test('a machine without gh that names no run says that those with a pull request are left out', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const machine = await offeringStarts(yw.url, yw.adminToken, {
    says: { lacks: ['forge_tool'], pipelines: { research: { fit: 'An answer, and no change' } }, answer_only: ['research'] },
  });
  machine.allRuns = false;
  const { form } = await openForm(page, yw, item);
  await form.getByRole('radio', { name: 'My agents' }).check();
  await form.getByRole('radio', { name: 'The work of another run' }).check();
  await expect(form.getByRole('group', { name: 'Which run' })).toContainText(
    'alice-laptop named no run that another can begin from. On alice-laptop gh is not installed, so no run with a pull request is named.',
  );
  await machine.stop();
});

test('a machine whose yw is too old says what to update there, and starts a run from its base', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const machine = await offeringStarts(yw.url, yw.adminToken, { says: { begins_from: false } });
  const { form, send } = await openForm(page, yw, item);
  const from = form.getByRole('group', { name: 'Start from' });
  await expect(from.getByRole('radio', { name: 'An open pull request' })).toBeDisabled();
  await expect(from.getByRole('radio', { name: 'The work of another run' })).toBeDisabled();
  await expect(from).toHaveAccessibleDescription(/yw on alice-laptop is too old.*yw run listen/);
  await form.getByText('More about its pull request').click();
  await expect(form.getByRole('textbox', { name: 'Branch name' })).toBeDisabled();
  await form.getByRole('textbox', { name: 'Base branch' }).fill('release/2');
  await send.click();
  await expect(form).toHaveCount(0);
  await expect.poll(() => machine.orders).toMatchObject([{ kind: 'start', base: 'release/2' }]);
  await machine.stop();
});

test('a run like one that is over is started with what that one had, and an agents’ profile that is gone is named', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const { url, adminToken: token } = yw;
  const report = await startRun(url, token, item, MACHINE.host, RUN);
  await report({
    state: 'stopped', machine: MACHINE, began: { base: 'release/2', profile: 'slow' }, pipeline: { name: 'plan', step: 'plan', number: 1, of: 3 },
  });
  await releaseItem(url, token, item);
  const ready = { ready: { implementer: { program: 'Some Agent' }, reviewer: { ready: { program: 'Other Agent' } } } };
  const says = { agents: { usual: ready, profiles: { quick: ready } }, pipelines: { feature: { fit: 'Tests' }, plan: { fit: 'A plan first' } } };
  await listenForRuns(url, token, IN_STUDIO, STUDIO, { begins_from: true });
  const machine = await offeringStarts(url, token, { says });
  await signIn(page, url, token);
  await page.goto(`${url}/ui/kanban/items/${item}`);
  await dialog(page, 'Item widgets#42').getByRole('button', { name: `Actions for run ${RUN}` }).click();
  await page.getByRole('menuitem', { name: 'Start another like it…' }).click();

  const form = dialog(page, 'Claim widgets#42');
  await expect(form.getByRole('radio', { name: 'alice-laptop · api' })).toBeChecked();
  await expect(form).toContainText('no run can work with the agents of profile slow');
  await expect(form.getByRole('radio', { name: /^As the machine is set/ })).toBeChecked();
  await expect(form.getByRole('radio', { name: /^plan/ })).toBeChecked();
  await expect(form.getByRole('combobox', { name: 'Base branch' })).toHaveValue('release/2');
  await form.getByRole('button', { name: 'Claim', exact: true }).click();
  await expect(form).toHaveCount(0);
  await expect.poll(() => machine.orders).toMatchObject([{ kind: 'start', item, base: 'release/2', pipeline: 'plan' }]);
  await machine.stop();
});

test('a start in the pull request the person has in review is told of once it was refused, and asked for again in that pull request', async ({ page, yw }) => {
  const item = await readyItem(yw);
  const { url, adminToken: token } = yw;
  await claimItem(url, token, item, await openSession(url, token, MACHINE.host));
  await startReview(url, token, item, 'acme/widgets#12');
  const machine = await offeringStarts(url, token);
  machine.pulls = [pullOf(12, 'Export the orders', { author: 'alice', is_own: true })];
  await signIn(page, url, token);
  await page.goto(`${url}/ui/kanban/items/${item}`);
  const window = dialog(page, 'Item widgets#42');
  await window.getByRole('button', { name: 'Have agents work on it…' }).click();
  const form = dialog(page, 'Claim widgets#42');
  const number = form.getByRole('textbox', { name: 'Or type its number' });
  await expect(number).toHaveValue('acme/widgets#12');
  await expect(form).toContainText('Export the orders');
  await form.getByRole('button', { name: 'Claim', exact: true }).click();
  await expect(form).toHaveCount(0);
  await expect.poll(() => machine.orders).toHaveLength(1);

  const order = machine.orders[0]?.id ?? 0;
  await takeOrder(url, token, order, CHECKOUT, RUN);
  await endOrder(url, token, order, CHECKOUT, 'The pool of worktrees is full.');
  await expect(window).toContainText('The pool of worktrees is full.');
  await window.getByRole('button', { name: 'Try again…' }).click();
  await expect(form.getByRole('radio', { name: 'My agents' })).toBeChecked();
  await expect(number).toHaveValue('acme/widgets#12');
  await machine.stop();
});
