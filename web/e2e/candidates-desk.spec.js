// @ts-check
/**
 * The candidates of a person's machines, in a real browser against the real server; the machine is played by the
 * calls it makes. Changes that the person picks are put together and checked, and what the machine lacks for it is
 * named before anything is sent. What the machine found wrong is read and checked once more without one change; what
 * the person is at stays while others change the list beside it; what was approved is published by a press beside its
 * proposal; and before a machine listens no more the page names its check.
 */

import { approveCandidate, declineCandidate, finishPublication, leadPublication, proposeCandidate } from './candidates-api.js';
import { candidateOf, here, keepingCandidates, kept, process, report, scenario } from './candidates-machine.js';
import { expect, test } from './fixtures.js';
import { signIn } from './sign-in.js';
import { pullOf } from './starts-machine.js';

/** The candidates of the person's machines. @param {import('@playwright/test').Page} page */
const desk = (page) => page.getByRole('region', { name: 'On your machines' });

/** How long it takes until the page looks again at what goes on, in milliseconds. */
const LOOKS_AGAIN = { timeout: 15_000 };

test('two branches that a person picks are checked together, and the page tells how it goes and that they break a check', async ({ page, yw }) => {
  const machine = await keepingCandidates(yw.url, yw.memberToken);
  const scenarios = { told: { first: [scenario('release')], more: 0 } };
  machine.here = here({ scenarios });
  machine.pulls = [
    pullOf(41, 'Totals round to cents', { branch: 'totals' }), pullOf(42, 'Taxes per region', { branch: 'taxes' }), pullOf(43, 'A new footer', { is_fork: true }),
  ];
  let key = '';
  machine.answer = (want) => {
    key = want.key ?? '';
    machine.here = here({ scenarios, processes: [process(key, 'check', null)] });
    return 'began';
  };
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/candidates`);
  await desk(page).getByRole('button', { name: 'Check changes together…' }).click();
  const form = page.getByRole('dialog', { name: 'Check changes together' });
  await expect(form.getByRole('checkbox', { name: /^#43 A new footer/ })).toBeDisabled();
  await form.getByRole('checkbox', { name: /^#42 Taxes per region/ }).check();
  await form.getByRole('checkbox', { name: /^#41 Totals round to cents/ }).check();
  await form.getByRole('button', { name: 'Check them' }).click();

  await expect(form).toHaveCount(0);
  await expect(desk(page).getByText('Putting the changes of release together')).toBeFocused();
  expect(machine.asked).toEqual([{ do: 'check', key: expect.stringMatching(/^[0-9a-f]{32}$/), scenario: 'release', changes: { branches: ['taxes', 'totals'] } }]);

  machine.here = here({ scenarios, kept: [kept('a', { standing: 'checking' })], processes: [process(key, 'check', 'a')] });
  await expect(desk(page)).toContainText('Checking, 3 of 25 trials', LOOKS_AGAIN);
  machine.reports.set(candidateOf('a'), report('a'));
  machine.here = here({ scenarios, kept: [kept('a', { standing: 'broken' })], processes: [process(key, 'check', 'a', { state: { kind: 'done' } })] });
  await expect(desk(page)).toContainText('Its changes break it', LOOKS_AGAIN);
  await desk(page).getByRole('button', { name: 'release for production' }).click();
  await expect(desk(page)).toContainText('totals and taxes break tests together.');
  await expect(desk(page).locator('pre')).toContainText('line 40 of the tests');
  await machine.stop();
});

test('what a person picked stays while the list is searched and after the machine refused the check, and the form says why', async ({ page, yw }) => {
  const machine = await keepingCandidates(yw.url, yw.memberToken);
  machine.here = here({ scenarios: { told: { first: [scenario('release')], more: 0 } } });
  machine.pulls = [pullOf(41, 'Totals round to cents', { branch: 'totals' }), pullOf(42, 'Taxes per region', { branch: 'taxes' })];
  machine.answer = () => ({ refused: { not_started: 'no space left on device' } });
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/candidates`);
  await desk(page).getByRole('button', { name: 'Check changes together…' }).click();
  const form = page.getByRole('dialog', { name: 'Check changes together' });
  await form.getByRole('checkbox', { name: /^#41 Totals round to cents/ }).check();
  await form.getByRole('searchbox', { name: 'Search the pull requests' }).fill('Taxes');
  await expect(form.getByRole('checkbox', { name: /^#41/ })).toHaveCount(0);
  await form.getByRole('checkbox', { name: /^#42 Taxes per region/ }).check();
  await form.getByRole('button', { name: 'Check them' }).click();

  await expect(form.getByRole('alert')).toContainText('no space left on device');
  await expect(form.getByRole('button', { name: 'Check them' })).toBeFocused();
  await expect(form.getByRole('list', { name: 'Picked changes' }).getByRole('listitem')).toContainText(['totals', 'taxes']);
  await machine.stop();
});

test('a variable that the checks of a scenario take and the machine does not have is named before anything is sent', async ({ page, yw }) => {
  const machine = await keepingCandidates(yw.url, yw.memberToken);
  const lacks = { changes: { first: [], more: 0 }, checks: { first: ['REGISTRY_TOKEN'], more: 0 }, publication: { first: [], more: 0 } };
  machine.here = here({ scenarios: { told: { first: [scenario('release'), scenario('nightly', { lists_changes: true, lacks })], more: 0 } } });
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/candidates`);
  await desk(page).getByRole('button', { name: 'Check changes together…' }).click();
  const form = page.getByRole('dialog', { name: 'Check changes together' });
  await expect(form).not.toContainText('REGISTRY_TOKEN');
  await form.getByRole('radio', { name: /^nightly/ }).check();
  await expect(form.getByRole('status').filter({ hasText: 'REGISTRY_TOKEN' })).toContainText('the changes are blamed');
  await expect(form.getByRole('button', { name: 'Check them' })).not.toHaveAttribute('aria-disabled');
  expect(machine.asked).toEqual([]);
  await machine.stop();
});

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

test('an approved candidate is published by one press, and an event of the project takes neither the question nor the refusal', async ({ page, yw }) => {
  const machine = await keepingCandidates(yw.url, yw.memberToken);
  const has = { scenarios: { told: { first: [scenario('release')], more: 0 } }, kept: [kept('a')] };
  machine.here = here(has);
  const proposal = await proposeCandidate(yw.url, yw.memberToken, 'a');
  await approveCandidate(yw.url, yw.adminToken, proposal);
  const words = ['Something else ended at production since.', 'Propose it anew.'];
  machine.answer = (want) => {
    const state = { kind: 'refused', code: 'recipient_moved', words: words.join('\n') };
    machine.here = here({ ...has, processes: [process(want.key ?? '', 'publish', 'a', { proposal, state })] });
    return 'began';
  };
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/candidates/${proposal}`);
  const inspector = page.locator('[data-region="inspector"]');
  /** Has the inspector replaced by an event of the project. @param {string} digit what is proposed for that */
  const isReplaced = async (digit) => {
    await inspector.evaluate((region) => region.setAttribute('data-before', ''));
    await proposeCandidate(yw.url, yw.memberToken, digit);
    await expect(page.locator('[data-region="inspector"]:not([data-before])')).toHaveCount(1);
  };
  const publish = inspector.getByRole('button', { name: 'Publish it' });
  await publish.click();
  const question = page.getByRole('dialog', { name: 'Publish release to production?' });
  await expect(question).toContainText('round-the-totals');
  await expect(question).toContainText('cccccccccccc');
  await expect(question).toContainText('bob-mac');
  await expect(question).toContainText('It cannot be stopped from here once it began.');
  const cancel = question.getByRole('button', { name: 'Cancel' });
  await cancel.focus();
  await isReplaced('b');
  await expect(cancel).toBeFocused();

  await question.getByRole('button', { name: 'Publish it' }).evaluate((button) => {
    if (button instanceof HTMLElement) {
      button.click();
      button.click();
    }
  });
  await expect(question).toHaveCount(0);
  await expect(inspector).toContainText(words.join('\n'), { ...LOOKS_AGAIN, useInnerText: true });
  await expect(publish).toBeFocused();
  await isReplaced('d');
  await expect(inspector).toContainText(words.join('\n'), { useInnerText: true });
  await expect(publish).toBeFocused();
  expect(machine.asked).toEqual([{ do: 'publish', key: expect.stringMatching(/^[0-9a-f]{32}$/), candidate: candidateOf('a'), proposal }]);
  await machine.stop();
});

test('a candidate that was published before all that the page lists is not offered again', async ({ page, yw }) => {
  const machine = await keepingCandidates(yw.url, yw.memberToken);
  machine.here = here({ scenarios: { told: { first: [scenario('release')], more: 0 } }, kept: [kept('a'), kept('b')] });
  const published = await proposeCandidate(yw.url, yw.memberToken, 'a');
  await approveCandidate(yw.url, yw.adminToken, published);
  await leadPublication(yw.url, yw.memberToken, published);
  await finishPublication(yw.url, yw.memberToken, published);
  for (let closed = 0; closed < 25; closed += 1) {
    await declineCandidate(yw.url, yw.adminToken, await proposeCandidate(yw.url, yw.memberToken, 'c'), 'Not now');
  }
  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/candidates`);
  await expect(page.locator(`[data-region="list"] [data-candidate="${candidateOf('a')}"]`)).toHaveCount(0);
  await expect(desk(page).getByText('bbbbbbbbbbbb')).toBeVisible();
  await expect(desk(page).getByText('aaaaaaaaaaaa')).toHaveCount(0);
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
