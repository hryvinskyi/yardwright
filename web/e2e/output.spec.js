// @ts-check
/**
 * What the programs of a run printed and where its work is, asked of the run's machine from the window
 * of its item, in a real browser against the real server. The output that says most is shown first, from
 * its end; it grows while its program works and keeps the place of whoever reads above; what was printed
 * before is read when it is asked for, and words are found in it; one that is gone from the machine is
 * said to be. A check in the steps leads to all it
 * printed. The work is opened in a tree for the member, who goes from there and from a changed file into
 * the editor they chose or described, on this computer or on the one they say the machine is on. A machine that
 * does not listen is said to, with the command that tells the same, and what the server refuses to ask says why.
 */

import { expect, test } from './fixtures.js';
import { runOn, sendSteps, startRun, tellChanges } from './machine-api.js';
import { MACHINE, listening, printed } from './run-machine.js';
import { seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';

const RUN = 'r-0123456789ab';

/** @param {import('@playwright/test').Page} page @param {string} program */
const text = (page, program) => page.getByRole('region', { name: `What ${program} printed` });

/** @param {import('@playwright/test').Page} page */
const outputs = (page) => page.getByRole('navigation', { name: 'Outputs' });

/** Numbered lines, the first of them `from`. @param {number} from @param {number} count */
const lines = (from, count) => Array.from({ length: count }, (_, at) => `line ${from + at}\n`).join('');

/**
 * A run of alice whose machine listens, with a browser signed in as her.
 * @param {{ page: import('@playwright/test').Page, yw: import('./server-process.js').RunningServer }} given
 * @param {Record<string, unknown> & { state: string }} standing
 */
async function running({ page, yw }, standing) {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, MACHINE.host, RUN);
  await report({ machine: MACHINE, ...standing });
  const machine = await listening(yw.url, yw.adminToken, RUN);
  await signIn(page, yw.url, yw.adminToken);
  return { report, machine, address: `${yw.url}/ui/kanban/items/${seeded.queued}/runs/${RUN}` };
}

test('what failed is shown first from its end, and what a program at work prints is added while the place above it stays', async ({ page, yw }) => {
  const { machine, address } = await running({ page, yw }, { state: 'checking' });
  machine.outputs = [
    printed(1, 'Installed\n', { program: 'install', stage: 'preparing' }),
    printed(2, `\u001b[31mexpected 3, was 2\u001b[0m\n<b>${'x'.repeat(40)}</b>\n`, { end: 'failed' }),
    printed(3, '', { program: 'lint' }),
  ];
  await page.goto(address);
  await page.getByRole('link', { name: 'Output', exact: true }).click();
  await expect(page).toHaveURL(`${address}/output`);
  await expect(text(page, 'unit')).toContainText(`expected 3, was 2\n<b>${'x'.repeat(40)}</b>`);
  await expect(page.locator('.changes__bar')).toContainText('unit · checking, round 1 · failed after 5 s');
  await outputs(page).getByRole('link', { name: /lint/ }).click();
  await expect(page).toHaveURL(`${address}/output/3`);
  await expect(text(page, 'lint')).toContainText('It printed nothing.');
  machine.outputs = machine.outputs.map((one) => (one.number === 1 ? { ...one, isGone: true } : one));
  await outputs(page).getByRole('link', { name: /install/ }).click();
  await expect(text(page, 'install')).toContainText('What it printed is not on its machine any more.');
  await expect(outputs(page).getByRole('link', { name: /install/ })).toContainText('10 bytes, deleted');

  machine.outputs = [...machine.outputs, printed(4, lines(1, 200), { program: 'tests', end: null })];
  await outputs(page).getByRole('link', { name: /tests/ }).click();
  const box = text(page, 'tests');
  await expect(box.getByText('line 200')).toBeInViewport();
  machine.outputs = [...machine.outputs.slice(0, -1), printed(4, lines(1, 300), { program: 'tests', end: null })];
  await expect(box.getByText('line 300')).toBeInViewport();

  await box.focus();
  await page.keyboard.press('Home');
  await expect(box.getByText('line 1\n')).toBeInViewport();
  machine.outputs = [...machine.outputs.slice(0, -1), printed(4, lines(1, 400), { program: 'tests' })];
  const newest = page.getByRole('button', { name: 'New output below' });
  await expect(newest).toBeVisible();
  expect(await box.evaluate((element) => element.scrollTop)).toBe(0);
  await newest.click();
  await expect(box.getByText('line 400')).toBeInViewport();
  await expect(page.locator('.changes__bar')).toContainText('passed after 5 s');
  await machine.stop();
});

test('what was printed before is read when it is asked for, and words are found from the last to the first', async ({ page, yw }) => {
  const { machine, address } = await running({ page, yw }, { state: 'checking' });
  const long = `the first error\n${lines(1, 40_000)}another ERROR\n${lines(1, 99)}the last Error\nthe end\n`;
  machine.outputs = [printed(1, long, { end: 'failed' })];
  await page.goto(`${address}/output/1`);
  const box = text(page, 'unit');
  await expect(box.getByText('the end')).toBeInViewport();

  const find = page.getByRole('searchbox', { name: 'Find in the output' });
  await find.fill('error');
  const found = page.getByRole('group', { name: 'Find in the output' });
  await expect(found).toContainText('2 of 2');
  const gone = box.locator('mark[aria-current]');
  await expect(gone).toHaveText('Error');
  await find.press('Enter');
  await expect(found).toContainText('1 of 2');
  await expect(gone).toHaveText('ERROR');
  await expect(box).toContainText('before this was not looked through');

  const oldest = await box.locator('[data-seq]').first().getAttribute('data-seq');
  await box.getByRole('button', { name: 'Earlier output' }).click();
  await expect(found).toContainText('2 of 3');
  // Its first line is in sight, where the way to what comes before it was pressed.
  const [top, line] = await Promise.all([box.boundingBox(), box.locator(`[data-seq="${oldest}"]`).boundingBox()]);
  expect((line?.y ?? 0) - (top?.y ?? 0)).toBeGreaterThanOrEqual(0);
  expect((line?.y ?? 0) - (top?.y ?? 0)).toBeLessThan(120);
  await find.press('Enter');
  await expect(found).toContainText('1 of 3');
  await expect(gone).toHaveText('error');
  await expect(gone).toBeInViewport();
  await find.press('Shift+Enter');
  await expect(found).toContainText('2 of 3');
  await find.press('Enter');
  await expect(box.getByRole('button', { name: 'Earlier output' })).toBeHidden();
  await machine.stop();
});

test('a command that had to fail is told by whether it did, in the steps and among the outputs', async ({ page, yw }) => {
  const { machine, address } = await running({ page, yw }, { state: 'implementing' });
  machine.outputs = [
    printed(1, 'the new test passed\n', { program: 'new test', end: 'unexpected_pass' }),
    printed(2, 'the new test failed\n', { program: 'new test', end: 'expected_failure' }),
    printed(3, 'ok\n', { program: 'unit' }),
  ];
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [
    { kind: 'checked', name: 'new test', passed: false, had_to_fail: true, output: { start: 'the new test passed' }, whole: 1 },
    { kind: 'checked', name: 'new test', passed: true, had_to_fail: true, output: { start: 'the new test failed' }, whole: 2 },
  ]);
  await page.goto(address);
  await expect(page.getByText('new test passed, though it had to fail')).toBeVisible();
  await expect(page.getByText('new test failed, as it had to')).toBeVisible();
  await page.goto(`${address}/output`);
  // Of a round that is over, what went wrong is shown first.
  await expect(text(page, 'new test')).toContainText('the new test passed');
  await expect(page.locator('.changes__bar')).toContainText('passed after 5 s, though it had to fail');
  await page.goto(`${address}/output/2`);
  await expect(page.locator('.changes__bar')).toContainText('failed after 5 s, as it had to');
  await machine.stop();
});

test('a check in the steps leads to all it printed', async ({ page, yw }) => {
  const { machine, address } = await running({ page, yw }, { state: 'implementing' });
  machine.outputs = [printed(1, 'Nothing\n', { program: 'install' }), printed(2, `${lines(1, 9)}not told in the step\n`, { end: 'failed' }), printed(3, '', { program: 'agent', end: null })];
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [
    { kind: 'checked', name: 'unit', passed: false, output: { start: 'line 1' }, whole: 2 },
  ]);
  await page.goto(address);
  await page.getByRole('link', { name: 'All it printed' }).click();
  await expect(page).toHaveURL(`${address}/output/2`);
  await expect(text(page, 'unit')).toContainText('not told in the step');
  await machine.stop();
});

test('the work is opened in a tree for the member, who goes from it and from a changed file into their editor', async ({ page, context, yw }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  const { machine, address } = await running({ page, yw }, { state: 'waiting_for_person' });
  const path = `/home/alice/widgets runs/${RUN}-open`;
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [{ kind: 'entered', state: 'waiting_for_person', round: 1, program: null }]);
  await tellChanges(yw.url, yw.adminToken, RUN, 'c0de'.repeat(10), [{
    path: 'src/round.rs', kind: 'changed', added: 1, removed: 1, patch: { text: '@@ -6,2 +6,2 @@\n kept\n-was\n+is\n' },
  }]);
  await page.goto(address);
  expect(machine.asked).toEqual([]);

  const files = page.getByRole('button', { name: 'Files on alice-laptop' });
  await files.click();
  const strip = page.getByRole('region', { name: 'Files on alice-laptop' });
  await expect(strip).toContainText('Open the work to look at it');
  machine.onAsk = (want) => {
    if (want === 'open_tree') {
      machine.trees = { own: null, opened: { standing: 'opening', path } };
    }
  };
  await strip.getByRole('button', { name: 'Open the work here' }).click();
  await expect(strip).toContainText('Making it, and preparing it');
  const open = { standing: 'open', path, at: 'c0de'.repeat(10), is_ready: true, holds_changes: false, why: null };
  machine.trees = { own: null, opened: open };
  await expect(strip).toContainText('Opened for you at c0dec0de');
  const size = page.viewportSize();
  await page.setViewportSize({ width: 1280, height: 400 });
  await strip.getByRole('link', { name: 'Choose your editor' }).click();
  await expect(page.getByRole('heading', { name: 'Editor' })).toBeInViewport();
  await page.setViewportSize(size ?? { width: 1280, height: 720 });
  await page.getByRole('radio', { name: 'PhpStorm' }).check();
  await page.goBack();
  await files.click();
  await expect(strip.getByRole('link', { name: 'Open in PhpStorm' })).toHaveAttribute('href', `phpstorm://open?file=${encodeURIComponent(path)}`);
  await strip.getByRole('button', { name: 'Copy path' }).click();
  await expect(page.getByText('Path copied.')).toBeVisible();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(path);

  await page.getByRole('link', { name: /^Changes/ }).click();
  await expect(page.getByRole('link', { name: 'Open src/round.rs in PhpStorm' })).toHaveAttribute('href', `phpstorm://open?file=${encodeURIComponent(`${path}/src/round.rs`)}&line=7`);

  const older = 'b45e'.repeat(10);
  machine.trees = { own: null, opened: { ...open, at: older } };
  await files.click();
  await files.click();
  await expect(strip).toContainText('at b45eb45e, on no branch.What the run changed goes up to c0dec0de');
  await expect(page.getByRole('link', { name: 'Open src/round.rs in PhpStorm' })).toBeHidden();
  await expect(page.locator('.changes__bar')).toContainText('The tree opened for you is at b45eb45e');
  machine.trees = { own: null, opened: open };
  await files.click();
  await files.click();
  await expect(page.getByRole('link', { name: 'Open src/round.rs in PhpStorm' })).toBeVisible();

  machine.onAsk = (want) => {
    if (want === 'close_tree') {
      machine.trees = { own: null, opened: { ...open, holds_changes: true } };
    }
  };
  await strip.getByRole('button', { name: 'Remove it' }).click();
  await expect(strip).toContainText('It holds changes that are nowhere else');
  await expect(strip.getByRole('button', { name: 'Remove it' })).toBeHidden();
  machine.trees = { own: null, opened: open };
  await strip.getByRole('button', { name: 'Look again' }).click();
  const uncleaned = 'When the tree was to go, the clean-up command \'Stop the test services\' failed (exit status: 3).';
  machine.onAsk = (want) => {
    if (want === 'close_tree') {
      machine.trees = { own: null, opened: { standing: 'closed', why: uncleaned } };
    }
  };
  await strip.getByRole('button', { name: 'Remove it' }).click();
  await expect(strip).toContainText('Open the work to look at it');
  await expect(strip).toContainText(uncleaned);
  await expect(strip.getByRole('button', { name: 'Open the work here' })).toBeVisible();
  await expect(page.getByRole('link', { name: 'Open src/round.rs in PhpStorm' })).toBeHidden();
  const why = 'The run is over, so no tree is opened for it any more. Its work is in its branch.';
  machine.trees = { own: null, opened: { standing: 'none', why } };
  await files.click();
  await files.click();
  await expect(strip).toContainText(why);
  await machine.stop();
});

test('the files on another computer open there in an editor that an address leads to it, and any other gets the command', async ({ page, context, yw }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  const { machine, address } = await running({ page, yw }, { state: 'waiting_for_person' });
  const path = '/home/alice/widgets runs/one';
  const head = 'c0de'.repeat(10);
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [{ kind: 'entered', state: 'waiting_for_person', round: 1, program: null }]);
  await tellChanges(yw.url, yw.adminToken, RUN, head, [{
    path: 'src/round.rs', kind: 'changed', added: 1, removed: 1, patch: { text: '@@ -6,2 +6,2 @@\n kept\n-was\n+is\n' },
  }]);
  machine.trees = { own: null, opened: { standing: 'open', path, at: head, is_ready: true, holds_changes: false, why: null } };
  const files = page.getByRole('button', { name: 'Files on alice-laptop' });
  const strip = page.getByRole('region', { name: 'Files on alice-laptop' });
  const ofFile = page.getByRole('link', { name: /^Open src\/round\.rs in/ });

  await page.goto(`${yw.url}/ui/settings`);
  await page.getByRole('radio', { name: 'VS Code' }).check();
  await page.goto(`${address}/changes`);
  await expect(ofFile).toHaveAttribute('href', 'vscode://file/home/alice/widgets%20runs/one/src/round.rs:7');
  await files.click();
  await strip.getByRole('link', { name: 'Not on this computer?' }).click();
  await page.getByRole('button', { name: /^Where it is… alice-laptop/ }).click();
  const form = page.getByRole('form', { name: 'Where alice-laptop is' });
  await form.getByRole('radio', { name: /On another computer/ }).check();
  const name = form.getByRole('textbox', { name: 'Its name for SSH' });
  await name.fill('alice@build.example.com -v');
  await name.press('Enter');
  await expect(form.getByRole('alert')).toContainText('Write a host');
  await expect(name).toBeFocused();
  await name.fill('alice@build.example.com');
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(page.getByText('Its files are on another computer: alice@build.example.com.')).toBeVisible();
  await expect(page.getByRole('button', { name: /^Where it is… alice-laptop/ })).toBeFocused();

  await page.goto(`${address}/changes`);
  const there = 'vscode://vscode-remote/ssh-remote+alice@build.example.com/home/alice/widgets%20runs/one';
  await expect(ofFile).toHaveAttribute('href', `${there}/src/round.rs:7`);
  await files.click();
  await expect(strip.getByRole('link', { name: 'Open in VS Code' })).toHaveAttribute('href', there);

  await page.goto(`${yw.url}/ui/settings`);
  await page.getByRole('radio', { name: 'PhpStorm' }).check();
  await page.goto(`${address}/changes`);
  await files.click();
  await expect(strip).toContainText('no link leads PhpStorm there. In a terminal: ssh alice@build.example.com');
  await expect(strip).toContainText(path);
  await expect(strip.getByRole('link')).toHaveCount(0);
  await expect(ofFile).toHaveCount(0);
  await strip.getByRole('button', { name: 'Copy command' }).click();
  await expect(page.getByText('Command copied.')).toBeVisible();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe('ssh alice@build.example.com');
  await machine.stop();
});

test('an editor the person describes opens the files, once its address is one that the browser does not open itself', async ({ page, yw }) => {
  const { machine, address } = await running({ page, yw }, { state: 'waiting_for_person' });
  machine.trees = { own: '/home/alice/widgets', opened: { standing: 'none', why: null } };
  await page.goto(`${yw.url}/ui/settings`);
  await page.getByRole('radio', { name: 'Zed' }).check();
  await page.getByRole('radio', { name: 'Another one' }).check();
  const form = page.getByRole('form', { name: 'Another editor' });
  const pattern = form.getByRole('textbox', { name: 'Address' });
  await form.getByRole('textbox', { name: 'Name' }).fill('Mine');
  await pattern.fill('javascript:alert({path})');
  await pattern.press('Enter');
  await expect(form.getByRole('alert')).toContainText('Your browser opens such an address itself');
  await expect(pattern).toBeFocused();
  await page.reload();
  await expect(page.getByRole('radio', { name: 'Zed' })).toBeChecked();
  await page.getByRole('radio', { name: 'Another one' }).check();
  await form.getByRole('textbox', { name: 'Name' }).fill('Mine');
  await pattern.fill('mine://open?f={path}&l={line}');
  await form.getByRole('button', { name: 'Save' }).click();
  await expect(form.getByRole('status')).toHaveText('Saved. The files of a run open in it.');

  await page.goto(address);
  await page.getByRole('button', { name: 'Files on alice-laptop' }).click();
  await expect(page.getByRole('link', { name: 'Open in Mine' })).toHaveAttribute('href', 'mine://open?f=%2Fhome%2Falice%2Fwidgets&l=1');
  await page.goto(`${yw.url}/ui/settings`);
  await expect(page.getByRole('radio', { name: 'Another one' })).toBeChecked();
  await expect(pattern).toHaveValue('mine://open?f={path}&l={line}');
  await machine.stop();
});

test('a machine that does not listen is named with the command that tells the same there', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = runOn(yw.url, yw.adminToken, seeded.queued, RUN);
  await report({ state: 'checking', machine: MACHINE });
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${seeded.queued}/runs/${RUN}/output`);
  await expect(page.getByRole('dialog')).toContainText('Nothing listens in the run’s checkout on alice-laptop');
  await expect(page.getByRole('dialog')).toContainText(`yw run log ${RUN}`);
  await page.getByRole('button', { name: 'Files on alice-laptop' }).click();
  await expect(page.getByRole('region', { name: 'Files on alice-laptop' })).toContainText(`yw run tree ${RUN}`);
});

test('a page that is too old to ask says so over the outputs and over the files', async ({ page, yw }) => {
  const { machine, address } = await running({ page, yw }, { state: 'checking' });
  await page.route(`**/ui/api/runs/${RUN}/asks`, (route) => route.fulfill({ status: 403, json: { error: { code: 'form_expired', message: 'this page was opened under another session' } } }));
  await page.goto(`${address}/output`);
  const old = 'This page is too old to change anything. Reload it and try again.';
  await expect(page.getByRole('dialog')).toContainText(old);
  await page.getByRole('button', { name: 'Files on alice-laptop' }).click();
  await expect(page.getByRole('region', { name: 'Files on alice-laptop' })).toContainText(old);
  await machine.stop();
});
