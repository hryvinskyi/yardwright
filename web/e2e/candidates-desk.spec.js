// @ts-check
/**
 * The candidates of a person's machines, in a real browser against the real server; the machine is played by the
 * calls it makes. What the machine found wrong is read and checked once more without one change; what the person is
 * at stays while others change the list beside it; and before a machine listens no more the page names its check.
 */

import { proposeCandidate } from './candidates-api.js';
import { candidateOf, here, keepingCandidates, kept, process, report } from './candidates-machine.js';
import { expect, test } from './fixtures.js';
import { signIn } from './sign-in.js';

/** The candidates of the person's machines. @param {import('@playwright/test').Page} page */
const desk = (page) => page.getByRole('region', { name: 'On your machines' });

test('a person reads what breaks a candidate and has it checked without one of its changes', async ({ page, yw }) => {
  const machine = await keepingCandidates(yw.url, yw.memberToken);
  machine.here = here({ kept: [kept('a', { standing: 'broken' })] });
  machine.reports.set(candidateOf('a'), report('a'));
  machine.answer = (want) => {
    machine.here = here({ kept: [kept('a', { standing: 'broken' })], processes: [process(want.key ?? '', 'again', null)] });
    return 'began';
  };
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/candidates`);
  const row = desk(page).getByRole('button', { name: 'release for production' });
  await expect(row).toHaveAttribute('aria-expanded', 'false');
  await row.click();
  await expect(desk(page)).toContainText('totals and taxes break tests together. Without either one it passes.');
  const printed = desk(page).locator('pre');
  await expect(printed).toContainText('line 40 of the tests');
  expect(await printed.evaluate((box) => box.scrollTop + box.clientHeight >= box.scrollHeight - 1)).toBe(true);

  await desk(page).getByRole('button', { name: 'Check without totals' }).click();
  await expect(desk(page)).toContainText('Putting the changes of release together');
  expect(machine.asked).toEqual([{ do: 'again', key: expect.stringMatching(/^[0-9a-f]{32}$/), candidate: candidateOf('a'), how: { without: [0] } }]);
  await machine.stop();
});

test('an event of the project takes nothing from a person who is at a candidate of their machine', async ({ page, yw }) => {
  const machine = await keepingCandidates(yw.url, yw.memberToken);
  machine.here = here({ kept: [kept('a', { standing: 'broken' }), kept('b')] });
  machine.reports.set(candidateOf('a'), report('a'));
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/candidates`);
  await desk(page).getByRole('button', { name: 'release for production' }).first().click();
  await desk(page).getByRole('button', { name: 'Remove…' }).click();
  const question = page.getByRole('dialog', { name: 'Remove release for production?' });
  const cancel = question.getByRole('button', { name: 'Cancel' });
  await cancel.focus();
  await proposeCandidate(yw.url, yw.memberToken, 'b');
  await expect(page.locator(`[data-region="list"] [data-candidate="${candidateOf('b')}"]`)).toHaveCount(1);
  // What is proposed stands there alone from now on.
  await expect(desk(page).getByText('bbbbbbbbbbbb')).toHaveCount(0);
  await expect(cancel).toBeFocused();
  await cancel.click();
  await expect(desk(page)).toContainText('totals and taxes break tests together.');
  expect(machine.asked).toEqual([]);
  await machine.stop();
});

test('before a machine listens no more the page names the check that goes on there', async ({ page, yw }) => {
  const machine = await keepingCandidates(yw.url, yw.memberToken);
  machine.says = { repository: 'widgets', keeps_candidates: true, shows_setup: true, ends_and_checks: true };
  machine.here = here({ kept: [kept('a', { standing: 'checking' })], processes: [process('check-1', 'check', 'a')] });
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/settings`);
  await page.getByRole('button', { name: 'Stop listening on bob-mac · widgets' }).click();
  await expect(page.getByRole('group', { name: 'Stop listening on bob-mac · widgets?' })).toContainText('The check of release for production goes on to its end.');
  await machine.stop();
});
