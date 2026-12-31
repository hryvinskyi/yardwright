// @ts-check
/**
 * Remarks on the story of a run, in the window of its item, in a real browser against the real server: the
 * member who runs it remarks on a point of the story and on a picture, and the agent gets both as one message.
 * A remark whose point the agent told anew meanwhile stays, with the words it was about. A teammate reads the
 * story and remarks on nothing.
 */

import { expect, test } from './fixtures.js';
import { part } from './item-window.js';
import { sendPicture, sendSteps, startRun, takeWords, tellChanges } from './machine-api.js';
import { pageShot } from './pictures.js';
import { seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';

const RUN = 'r-0123456789ab';
const HEAD = `4ead${'0'.repeat(36)}`;
const SHOWN = `c0de${'0'.repeat(36)}`;

const AFTER = pageShot(320, 480, [40, 90, 160], SHOWN);

/** @type {import('./machine-api.js').RunStory} */
const STORY = {
  title: 'Late fees are rounded once',
  why: 'Cents got lost on long invoices.',
  changes: ['The fee is a rate for each day.', 'The sum is rounded at the end.', 'The export agrees with the invoice.'],
  checks: ['tests'],
  pull: 'acme/widgets#12',
  shared: true,
  views: [{ name: 'invoice', caption: 'The invoice', after: AFTER.named }],
};

/** A run of Alice's that waits for her with its story, a picture and a commit. @param {import('./server-process.js').RunningServer} yw */
async function toldRun(yw) {
  const { queued } = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, queued, 'alice-laptop', RUN);
  await report({ state: 'waiting_for_person', story: STORY });
  await sendPicture(yw.url, yw.adminToken, RUN, AFTER);
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [{ kind: 'entered', state: 'implementing', round: 1, program: 'Some Agent' }]);
  await tellChanges(yw.url, yw.adminToken, RUN, HEAD, []);
  return { report, window: `${yw.url}/ui/kanban/items/${queued}` };
}

test('the member who runs it remarks on a point of the story and on a picture, and both go to the agent as one message', async ({ page, yw }) => {
  const { window } = await toldRun(yw);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(window);
  const change = part(page.locator('.sheet'), 'Change');
  await expect(change.getByRole('button', { name: /^Remark on/ })).toHaveCount(5);

  const second = change.getByRole('button', { name: 'Remark on What changed, point 2: The sum is rounded at the end.' });
  await second.focus();
  await page.keyboard.press('Enter');
  await expect(change.getByRole('textbox', { name: 'Remark on What changed, point 2' })).toBeFocused();
  await page.keyboard.type('Round it up.');
  await page.keyboard.press('ControlOrMeta+Enter');
  await expect(second).toBeFocused();
  await expect(change.getByRole('listitem').nth(1)).toContainText('Round it up.');

  await change.getByRole('button', { name: 'After: The invoice', exact: true }).click();
  await page.getByRole('dialog', { name: 'After: The invoice' }).getByRole('button', { name: 'Remark…' }).click();
  await expect(change.getByRole('textbox', { name: 'Remark on After: The invoice' })).toBeFocused();
  await page.keyboard.type('The total is cut off.');
  await change.getByRole('button', { name: 'Keep the remark' }).click();

  const bar = change.getByRole('group', { name: 'Remarks' });
  await expect(bar).toContainText('2 remarks not sent yet.');
  await bar.getByRole('button', { name: 'Send to the agent' }).click();
  await expect(change.getByRole('group', { name: 'What waits for the agent' }).getByRole('button')).toBeVisible();
  await expect(change).not.toContainText('Round it up.');
  expect((await takeWords(yw.url, yw.adminToken, RUN)).text).toBe([
    'Remarks on what you changed, as of the commit 4ead0000:',
    'The story of your change, What changed, point 2\n> The sum is rounded at the end.\nRound it up.',
    'Remarks on what you changed, as of the commit c0de0000:',
    'The picture “invoice” after the change: The invoice\nThe total is cut off.',
  ].join('\n\n'));
});

test('a remark on a point that the agent told anew meanwhile stays, with the words it was about', async ({ page, yw }) => {
  const { report, window } = await toldRun(yw);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(window);
  const change = part(page.locator('.sheet'), 'Change');
  await change.getByRole('button', { name: /^Remark on What changed, point 2/ }).click();
  await page.keyboard.type('Round it up.');
  await change.getByRole('button', { name: 'Keep the remark' }).click();
  await expect(change.getByRole('listitem').nth(1)).toContainText('Round it up.');

  await report({ state: 'waiting_for_person', story: { ...STORY, changes: ['The fee is a rate for each day.', 'Every line is rounded.'] } });
  await page.goto(`${yw.url}/ui/kanban`);
  await page.goto(window);
  await expect(change.getByRole('listitem').nth(1)).toHaveText('Every line is rounded.');
  const kept = change.locator('.remark');
  await expect(kept).toContainText('What changed, point 2, written on an earlier version: The sum is rounded at the end.');
  await expect(kept).toContainText('Round it up.');
  await expect(change.getByRole('group', { name: 'Remarks' })).toContainText('1 remark not sent yet.');
});

test('a teammate reads the story and is offered no remark on it', async ({ page, yw }) => {
  const { window } = await toldRun(yw);
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(window);
  const change = part(page.locator('.sheet'), 'Change');
  await expect(change.getByRole('listitem')).toHaveText(STORY.changes);
  await change.getByRole('button', { name: 'After: The invoice', exact: true }).click();
  await expect(page.getByRole('dialog', { name: 'After: The invoice' }).getByRole('link', { name: 'Download' })).toBeVisible();
  await expect(page.getByRole('button', { name: /^Remark/ })).toHaveCount(0);
});
