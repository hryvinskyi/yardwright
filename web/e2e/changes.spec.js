// @ts-check
/**
 * What a run changed, in the window of its item, in a real browser against the real server: the member
 * who runs it reads the files line by line, by the mouse or from the keyboard, and sends remarks on
 * lines to the agent as one message. A remark stays with its line when the run commits again. A teammate
 * sees on the card how much was changed, and none of the lines. The person lays the lines out as they
 * read best, finds a file by its name and folds them all; a message that is too long is not sent, and
 * nothing of it is lost. What reviewers said stands at its line, and goes to the agent once the person
 * takes it among their remarks.
 */

import { expect, test } from './fixtures.js';
import { sendSteps, startRun, takeWords, tellChanges } from './machine-api.js';
import { expectSameDocument, markDocument } from './same-document.js';
import { TITLES, seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';
import { startReview } from './yw-api.js';

const RUN = 'r-0123456789ab';
const FIRST = `4ead${'0'.repeat(36)}`;
const SECOND = `c0de${'0'.repeat(36)}`;

const FEES = {
  path: 'src/billing/fees.rs',
  kind: 'changed',
  added: 2,
  removed: 1,
  patch: { text: '@@ -10,3 +10,4 @@ fn late_fee\n let days = overdue(due, now);\n-total.floor()\n+let fee = rate * days;\n+total + fee\n }\n' },
};
const LOGO = { path: 'web/logo.png', kind: 'added', added: 0, removed: 0, patch: 'binary' };

/** A run of Alice's that is at work and told what it changed. @param {import('./server-process.js').RunningServer} yw */
async function changedRun(yw) {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  await report({ state: 'implementing' });
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [{ kind: 'entered', state: 'implementing', round: 1, program: 'Some Agent' }]);
  await tellChanges(yw.url, yw.adminToken, RUN, FIRST, [FEES, LOGO]);
  return { window: `${yw.url}/ui/kanban/items/${seeded.queued}/runs/${RUN}`, report, item: seeded.queued };
}

test('the member who runs it reads what it changed and sends remarks on its lines as one message', async ({ page, yw }) => {
  const { window } = await changedRun(yw);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(window);
  await page.getByRole('link', { name: 'Changes 2' }).click();
  await expect(page).toHaveURL(`${window}/changes`);
  await markDocument(page);

  const fees = page.getByRole('region', { name: FEES.path });
  await expect(fees).toContainText('total.floor()');
  await expect(page.getByRole('region', { name: LOGO.path })).toContainText('Git shows no lines of this file');
  await fees.getByRole('button', { name: 'Remark on line 10: let days = overdue(due, now);' }).focus();
  await page.keyboard.press('ArrowDown');
  await expect(fees.getByRole('button', { name: 'Remark on removed line 11: total.floor()' })).toBeFocused();
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Enter');
  await page.keyboard.type('Round this up.');
  await page.keyboard.press('ControlOrMeta+Enter');
  await expect(fees.getByRole('button', { name: 'Remark on added line 11: let fee = rate * days;' })).toBeFocused();

  await tellChanges(yw.url, yw.adminToken, RUN, SECOND, [{
    ...FEES, added: 3, patch: { text: FEES.patch.text.replace('+10,4', '+10,5').replace('+let fee', '+let rate = daily();\n+let fee') },
  }]);
  await sendSteps(yw.url, yw.adminToken, RUN, 2, [{ kind: 'said', text: { start: 'I read the rate first' } }]);
  await expect(page.getByRole('status').filter({ hasText: 'up to c0de0000' })).toBeVisible();
  await expect(fees.locator('.dl--added').nth(1).locator('+ .remark')).toContainText('Round this up.');
  await expect(page.getByRole('region', { name: LOGO.path })).toHaveCount(0);

  const bar = page.getByRole('group', { name: 'Remarks' });
  await expect(bar).toContainText('1 remark not sent yet.');
  await bar.getByRole('button', { name: 'Send to the agent' }).click();
  await expect(bar).toHaveCount(0);
  await expectSameDocument(page);
  expect((await takeWords(yw.url, yw.adminToken, RUN)).text).toBe([
    'Remarks on what you changed, as of the commit 4ead0000:',
    'src/billing/fees.rs, line 11\n> let fee = rate * days;\nRound this up.',
  ].join('\n\n'));
});

test('a person who writes a remark while the run commits again goes on where they were', async ({ page, yw }) => {
  const { window } = await changedRun(yw);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${window}/changes`);
  const fees = page.getByRole('region', { name: FEES.path });
  const field = fees.getByRole('textbox', { name: 'Remark on line 11' });
  await fees.getByRole('button', { name: 'Remark on added line 11: let fee = rate * days;' }).click();
  await page.keyboard.type('Round up.');
  await page.keyboard.press('ArrowLeft');
  await page.keyboard.press('ArrowLeft');
  await page.keyboard.press('ArrowLeft');

  /** @param {string} head @param {number} above how many lines the run put above the one that is remarked on */
  const commit = async (head, above) => {
    const lines = Array.from({ length: above }, (_, at) => `+let part${at} = daily();\n`).join('');
    await tellChanges(yw.url, yw.adminToken, RUN, head, [{
      ...FEES, added: 2 + above, patch: { text: FEES.patch.text.replace('+10,4', `+10,${4 + above}`).replace('+let fee', `${lines}+let fee`) },
    }]);
    await sendSteps(yw.url, yw.adminToken, RUN, 1 + above, [{ kind: 'said', text: { start: `Commit ${above}` } }]);
    await expect(page.getByRole('status').filter({ hasText: `up to ${head.slice(0, 8)}` })).toBeVisible();
  };
  await commit(SECOND, 1);
  await expect(field).toBeFocused();
  await page.keyboard.type('it ');
  await expect(field).toHaveValue('Round it up.');

  await page.getByRole('searchbox', { name: 'Find a file' }).click();
  await commit(`beef${'0'.repeat(36)}`, 2);
  await expect(field).toHaveValue('Round it up.');
  await expect(page.getByRole('searchbox', { name: 'Find a file' })).toBeFocused();
});

test('a person who began to read is not taken to the file of the address when the run commits it later', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, seeded.queued, 'alice-laptop', RUN);
  await report({ state: 'implementing' });
  const long = { text: `@@ -1 +1,90 @@\n-old\n${'+new\n'.repeat(90)}` };
  const fees = { path: 'src/fees.rs', kind: 'changed', added: 90, removed: 1, patch: long };
  await tellChanges(yw.url, yw.adminToken, RUN, '4ead'.repeat(10), [fees]);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${seeded.queued}/runs/${RUN}/changes/src%2Flate.rs`);
  await expect(page.getByText('What the run committed leaves src/late.rs as it was.')).toBeVisible();
  const file = page.getByRole('region', { name: 'src/fees.rs' });
  await file.getByRole('button', { name: 'Remark on added line 2: new' }).click();
  await page.keyboard.type('Round ');

  await tellChanges(yw.url, yw.adminToken, RUN, 'c0de'.repeat(10), [fees, { ...fees, path: 'src/late.rs' }]);
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [{ kind: 'said', text: { start: 'Committed again' } }]);
  await expect(page.getByRole('region', { name: 'src/late.rs' })).toHaveCount(1);
  await page.keyboard.type('this up.');
  await expect(file.getByRole('textbox')).toHaveValue('Round this up.');
});

test('remarks on work that waits for its person are heard once they have the run go on', async ({ page, yw }) => {
  const { window, report } = await changedRun(yw);
  await report({ state: 'waiting_for_person' });
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${window}/changes`);
  const fees = page.getByRole('region', { name: FEES.path });
  await fees.getByRole('button', { name: 'Remark on added line 11: let fee = rate * days;' }).click();
  await page.keyboard.type('Round this up.');
  await page.keyboard.press('ControlOrMeta+Enter');
  const bar = page.getByRole('group', { name: 'Remarks' });
  await expect(bar).toContainText('The agent hears them once you have the run go on.');
  await bar.getByRole('button', { name: 'Send to the agent' }).click();
  await page.getByRole('group', { name: 'What waits for the agent' }).getByRole('button', { name: 'Have it go on' }).click();
  await expect(page.getByRole('dialog', { name: /go on$/ })).toContainText('in the same pull request');
});

test('the person lays the lines out as they read best, folds the files and finds one by its name', async ({ page, yw }) => {
  const { window } = await changedRun(yw);
  const moved = { path: 'src/billing/indent.rs', kind: 'changed', added: 2, removed: 2, patch: { text: '@@ -1,2 +1,2 @@\n-  begin()\n+    begin()\n-old()\n+new()\n' } };
  await tellChanges(yw.url, yw.adminToken, RUN, SECOND, [moved, LOGO]);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${window}/changes`);
  const file = page.getByRole('region', { name: moved.path });
  await expect(file.locator('.dl--removed')).toHaveCount(2);
  await expect(file.locator('.pairline')).toHaveCount(0);
  await expect(file.locator('.dl code').first()).toHaveCSS('white-space', 'pre-wrap');

  await page.getByRole('checkbox', { name: 'Hide spaces' }).check();
  await expect(file.locator('.dl--removed')).toHaveCount(1);
  await page.getByRole('checkbox', { name: 'Side by side' }).check();
  await expect(file.locator('.pairline').filter({ hasText: 'old()' })).toContainText('new()');
  await page.getByRole('checkbox', { name: 'Wrap lines' }).uncheck();
  await expect(file.locator('.dl code').first()).toHaveCSS('white-space', 'pre');

  await page.getByRole('button', { name: 'Fold all' }).click();
  await expect(file).toContainText(moved.path);
  await expect(file).not.toContainText('new()');
  await page.getByRole('button', { name: 'Open all' }).click();
  await expect(file).toContainText('new()');
  await page.getByRole('searchbox', { name: 'Find a file' }).fill('INDENT billing');
  await expect(file).toBeVisible();
  await expect(page.getByRole('region', { name: LOGO.path })).toHaveCount(0);
});

test('remarks that are too long for one message say by how much, and stay until they are shortened and sent', async ({ page, yw }) => {
  const { window } = await changedRun(yw);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${window}/changes`);
  const fees = page.getByRole('region', { name: FEES.path });
  await fees.getByRole('button', { name: 'Remark on added line 11: let fee = rate * days;' }).click();
  await fees.getByRole('textbox', { name: 'Remark on line 11' }).fill('x'.repeat(8000));
  await fees.getByRole('button', { name: 'Keep the remark' }).click();
  const bar = page.getByRole('group', { name: 'Remarks' });
  await expect(bar.getByRole('alert')).toContainText(/This is \d+ characters longer than what is said at once/);
  await expect(bar.getByRole('button', { name: 'Send to the agent' })).toBeDisabled();

  await page.reload();
  await fees.getByRole('button', { name: 'Change', exact: true }).click();
  await expect(fees.getByRole('textbox', { name: 'Remark on line 11' })).toHaveValue('x'.repeat(8000));
  await fees.getByRole('textbox', { name: 'Remark on line 11' }).fill('Round this up.');
  await fees.getByRole('button', { name: 'Keep the remark' }).click();
  await bar.getByRole('button', { name: 'Send to the agent' }).click();
  await expect(bar).toHaveCount(0);
  expect((await takeWords(yw.url, yw.adminToken, RUN)).text).toContain('Round this up.');
});

test('what a reviewer said stands at its line and is sent to the agent with what the person adds to it', async ({ page, yw }) => {
  const { window } = await changedRun(yw);
  const at = 'https://github.com/acme/widgets/pull/12#discussion_r1';
  const talk = (/** @type {number | null} */ line, /** @type {string} */ quote, /** @type {string} */ text) => ({
    path: FEES.path, side: 'now', line, quote, settled: false, comments: [{ author: 'carol', text, cut: false, at: '2026-03-01T00:00:00Z', url: line === null ? `${at}2` : at }],
  });
  await page.route(`**/ui/api/runs/${RUN}/reviewers`, (route) => route.fulfill({
    json: { status: 'said', pr: 'acme/widgets#12', more: false, talks: [talk(11, 'let fee = rate * days;', 'Is a <b>part</b> of a day free?'), talk(null, '', 'Split this file.')] },
  }));
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${window}/changes`);
  await expect(page.getByText('Reviewers of acme/widgets#12: 2 conversations open.')).toBeVisible();
  const fees = page.getByRole('region', { name: FEES.path });
  await expect(fees.locator('.dl--added').first().locator('+ .review-talk')).toContainText('Is a <b>part</b> of a day free?');
  await expect(fees.locator('.review-talk').filter({ hasText: 'Split this file.' }).getByRole('button', { name: 'Add to the remarks' })).toHaveCount(0);

  await fees.getByRole('button', { name: 'Remark on added line 11: let fee = rate * days;' }).click();
  await fees.getByRole('textbox', { name: 'Remark on line 11' }).fill('Read the contract.');
  await fees.getByRole('button', { name: 'Add to the remarks' }).click();
  await expect(fees.getByRole('textbox', { name: 'Remark on line 11' })).toBeFocused();
  await fees.getByRole('textbox', { name: 'Remark on line 11' }).pressSequentially(' It is.');
  await fees.getByRole('button', { name: 'Keep the remark' }).click();
  await page.getByRole('group', { name: 'Remarks' }).getByRole('button', { name: 'Send to the agent' }).click();
  await expect(page.getByRole('group', { name: 'Remarks' })).toHaveCount(0);
  const { text } = await takeWords(yw.url, yw.adminToken, RUN);
  expect(text).toContain('Read the contract.\n\ncarol wrote in the review: Is a <b>part</b> of a day free?');
  expect(text).toContain(at);
  expect(text).toContain('It is.');
});

test('when nothing of the reviewers can be read, the page says why and shows the changes all the same', async ({ page, yw }) => {
  const { window, item } = await changedRun(yw);
  await startReview(yw.url, yw.adminToken, item, 'acme/widgets#13');
  const reviewers = `**/ui/api/runs/${RUN}/reviewers`;
  await page.route(reviewers, (route) => route.fulfill({ json: { status: 'unanswered', pr: 'acme/widgets#13', more: false, talks: [] } }));
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${window}/changes`);
  await expect(page.getByText('What reviewers say on acme/widgets#13 is not shown: the tracker did not answer.')).toBeVisible();
  await expect(page.getByRole('region', { name: FEES.path })).toContainText('total.floor()');

  await page.unroute(reviewers);
  await page.getByRole('button', { name: 'Read again' }).click();
  await expect(page.getByText('What reviewers say on acme/widgets#13 is not shown: yw does not read that pull request.')).toBeVisible();
  await expect(page.getByRole('region', { name: FEES.path })).toContainText('total.floor()');
});

test('a teammate sees how much a run changed and none of its lines', async ({ page, yw }) => {
  const { window } = await changedRun(yw);
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/kanban`);
  await expect(page.locator('.card').filter({ hasText: TITLES.queued })).toContainText('2 files');
  await page.goto(`${window}/changes`);
  await expect(page.getByRole('dialog')).toContainText('This run is alice’s');
  await expect(page.getByRole('dialog')).not.toContainText('total.floor()');
});
