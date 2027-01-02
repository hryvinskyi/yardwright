// @ts-check
/**
 * Looking at and changing the pipelines of a machine, in a real browser against the real server; the machine is
 * played by the calls it makes, with the seal of its code. A person sees the steps as a graph and supposes what a
 * step comes to, changes them as fields and as text, sees what saving changes in the file, and saves.
 */

import { described, fits, lookedAt, LISTED, nowhere, step, TRIAGE } from '../test/machine-pipelines-sample.js';
import { expect, test } from './fixtures.js';
import { CODE, takesCommands } from './sealed-machine.js';
import { signIn } from './sign-in.js';

/** @typedef {import('@playwright/test').Page} Page */
/** @typedef {import('./server-process.js').RunningServer} RunningServer */
/** @typedef {import('./sealed-machine.js').PipelinesAsk} PipelinesAsk */

/** Which steps a run takes, by what the answer is supposed to come to. @param {string | undefined} outcome */
const tried = (outcome) => ({
  steps: TRIAGE.map(({ name }, at) => (at === 0
    ? { name, passage: 'taken' }
    : { name, passage: outcome === undefined ? 'not_known' : outcome === 'bug' ? 'taken' : 'left_out', because: { step: 'triage' } })),
  ...(outcome === undefined ? {} : { ends: outcome === 'bug' ? 'pull_request' : 'answer' }),
});

/** A machine with the pipelines of the sample. @param {RunningServer} yw */
async function withPipelines(yw) {
  const machine = await takesCommands(yw.url, yw.adminToken);
  machine.pipelines.answer = (ask) => {
    if (ask.want === 'look') {
      return { looked: lookedAt({ tried: tried(ask.supposed?.outcomes.triage) }) };
    }
    return ask.want === 'read' && ask.name === undefined ? LISTED : { stands: ask.name === 'triage' ? described() : nowhere(ask.name ?? '') };
  };
  return machine;
}

/** Shows the pipelines with the code. @param {Page} page @param {RunningServer} yw */
async function openList(page, yw) {
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/settings`);
  await page.getByRole('button', { name: 'Look at the pipelines on alice-laptop · api' }).click();
  await page.keyboard.type(CODE);
  await page.keyboard.press('Enter');
  const list = page.getByRole('region', { name: 'Pipelines there' });
  await expect(list).toBeVisible();
  return list;
}

test('the graph shows which steps a run takes once its answer is supposed', async ({ page, yw }) => {
  const machine = await withPipelines(yw);
  const list = await openList(page, yw);
  await expect(list.getByText('No run can follow it: it has no steps')).toBeVisible();
  await list.getByRole('button', { name: 'Open triage' }).click();
  const form = page.getByRole('form', { name: 'Pipeline triage' });
  const fix = form.getByRole('listitem').filter({ hasText: 'When triage comes to bug' }).first();
  await expect(fix.getByText('Not known yet')).toBeVisible();
  await form.getByLabel('Suppose triage comes to').selectOption('question');
  await expect(fix.getByText('Left out')).toBeVisible();
  await expect(form.getByText('The run ends with: The answer, without a pull request')).toBeVisible();
  await form.getByLabel('Suppose triage comes to').selectOption('bug');
  await expect(fix.getByText('Taken', { exact: true })).toBeVisible();
  await machine.stop();
});

test('a step that is added goes to the text and to the file, and the list says that it was saved', async ({ page, yw }) => {
  const machine = await withPipelines(yw);
  const list = await openList(page, yw);
  await list.getByRole('button', { name: 'Open triage' }).click();
  const form = page.getByRole('form', { name: 'Pipeline triage' });
  await form.getByRole('button', { name: 'Steps', exact: true }).click();
  await form.getByRole('button', { name: 'Add a step' }).click();
  await expect(form.getByLabel('Name', { exact: true }).last()).toBeFocused();
  await page.keyboard.type('read');
  await form.getByLabel('What it does').last().selectOption('review');
  await expect(form.getByText('A run can follow this.')).toBeVisible();
  await expect(form.getByRole('group', { name: 'What saving changes in the file' })).toContainText('title = "Another"');
  await form.getByRole('button', { name: 'Text', exact: true }).click();
  await expect(form.getByRole('textbox', { name: 'The text of the file' })).toHaveValue(lookedAt().text);
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(list.getByText('Saved triage. The runs that begin next can follow it.')).toBeVisible();
  const drafts = machine.pipelines.asked.filter(({ want }) => want === 'look');
  expect(JSON.stringify(drafts)).toContain(JSON.stringify(step('read', 'review')));
  expect(machine.pipelines.asked.find(({ want }) => want === 'change')).toMatchObject({ name: 'triage', seen: 'a'.repeat(64), wanted: { text: lookedAt().text } });
  await machine.stop();
});

test('a new pipeline is named, written by the keyboard on a phone, and says why no run can follow it', async ({ page, yw }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const machine = await withPipelines(yw);
  const { answer } = machine.pipelines;
  machine.pipelines.answer = (ask) => (ask.want === 'look' ? { looked: lookedAt({ reads: { unfit: 'a pipeline has at least one step' }, tried: undefined, changes: [] }) } : answer(ask));
  const list = await openList(page, yw);
  const start = list.getByRole('form', { name: 'New pipeline' });
  await start.getByLabel('Name').fill('triage');
  await page.keyboard.press('Enter');
  await expect(start.getByText('A pipeline has that name already.')).toBeVisible();
  await start.getByLabel('Name').fill('mine');
  await page.keyboard.press('Enter');
  const form = page.getByRole('form', { name: 'Pipeline mine' });
  await expect(form.getByText('No run can follow this: a pipeline has at least one step')).toBeVisible();
  await expect(form.getByRole('button', { name: 'Graph' })).toBeEnabled();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await form.getByRole('button', { name: 'Cancel' }).click();
  await expect(list).toBeVisible();
  await machine.stop();
});

test('the usual pipeline is looked at and not changed', async ({ page, yw }) => {
  const machine = await withPipelines(yw);
  const { answer } = machine.pipelines;
  machine.pipelines.answer = (ask) => (ask.name === 'feature' && ask.want === 'read' ? { stands: described({ name: 'feature', digest: null, can_change: false, versions: [], reads: fits() }) } : answer(ask));
  const list = await openList(page, yw);
  await list.getByRole('button', { name: 'Look at feature' }).click();
  const shown = page.getByRole('region', { name: 'Pipeline feature' });
  await expect(shown.getByRole('button', { name: 'Steps', exact: true })).toHaveCount(0);
  await expect(shown.getByRole('button', { name: 'Save' })).toHaveCount(0);
  await shown.getByRole('button', { name: 'Text' }).click();
  await expect(shown.getByRole('textbox', { name: 'The text of the file' })).toHaveAttribute('readonly');
  await machine.stop();
});

test('a step without the commands it is to run is not saved, and says so where they stand', async ({ page, yw }) => {
  const machine = await withPipelines(yw);
  const list = await openList(page, yw);
  await list.getByRole('button', { name: 'Open triage' }).click();
  const form = page.getByRole('form', { name: 'Pipeline triage' });
  await form.getByRole('button', { name: 'Steps', exact: true }).click();
  await form.getByText('3. checks').click();
  await form.getByLabel('What runs').selectOption('own');
  await form.getByRole('button', { name: 'Remove row 1' }).click();
  await expect(form.getByText('No run can follow this yet: step checks has no command.')).toBeVisible();
  await expect(form.getByText('A run can follow this.')).toBeHidden();
  await form.getByRole('button', { name: 'Graph', exact: true }).click();
  await form.getByRole('button', { name: 'Save' }).click();
  const commands = form.getByRole('group', { name: 'Commands of this step' });
  await expect(commands).toBeFocused();
  await expect(commands.getByText('The step has no command. Add one, or have the required checks run.')).toBeVisible();
  await form.getByRole('button', { name: 'Graph', exact: true }).click();
  await expect(form.getByText('Not saved: The step has no command.')).toBeVisible();
  expect(machine.pipelines.asked.filter(({ want }) => want === 'change')).toEqual([]);
  await machine.stop();
});

test('a machine that listens with another code by now is asked with that one, and what was typed stays', async ({ page, yw }) => {
  const machine = await withPipelines(yw);
  const list = await openList(page, yw);
  await list.getByRole('button', { name: 'Open triage' }).click();
  const form = page.getByRole('form', { name: 'Pipeline triage' });
  await expect(form.getByText('A run can follow this.')).toBeVisible();
  await form.getByRole('button', { name: 'Steps', exact: true }).click();
  const title = form.getByLabel('What the pipeline is for');
  const answers = '**/run-listeners/*/asks/*';
  await page.route(answers, (route) => route.fulfill({ json: { answer: 'not_opened' } }));
  await title.fill('Another');
  await expect(form.getByText('The machine has another code now.')).toBeVisible();
  await expect(title).toBeFocused();
  await page.unroute(answers);
  await page.getByLabel(/^Code from the terminal/).fill(CODE);
  await page.keyboard.press('Enter');
  await expect(form.getByText('A run can follow this.')).toBeVisible();
  await expect(title).toHaveValue('Another');
  await machine.stop();
});
