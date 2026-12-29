// @ts-check
/**
 * Making and changing the pool of worktrees of a machine, in a real browser against the real server; the
 * machine is played by the calls it makes, with the seal of its code. A pool that is made names the runs in
 * its way first, and then the page tells how far its worktrees are. What somebody holds is named with what
 * releases it, and a refused field takes the focus, also on a phone, where nothing is wider than the page.
 */

import { expect, test } from './fixtures.js';
import { CODE, POOL_FIELDS, poolStands, takesCommands } from './sealed-machine.js';
import { signIn } from './sign-in.js';

/** @typedef {import('@playwright/test').Page} Page */
/** @typedef {import('./server-process.js').RunningServer} RunningServer */

/** @param {Page} page */
const worktrees = (page) => page.getByRole('button', { name: 'Change the worktrees on alice-laptop · api' });

/** Signs alice in and opens the form of the pool with the code. @param {Page} page @param {RunningServer} yw */
async function openForm(page, yw) {
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/settings`);
  await worktrees(page).click();
  await expect(page.getByRole('textbox', { name: 'Code from the terminal of yw run listen' })).toBeFocused();
  await page.keyboard.type(CODE);
  await page.keyboard.press('Enter');
  const form = page.getByRole('form', { name: 'The pool of worktrees there' });
  await expect(form).toBeVisible();
  return form;
}

test('a pool made from the form names the runs in its way, and once it is made the page tells how far its worktrees are', async ({ page, yw }) => {
  const machine = await takesCommands(yw.url, yw.adminToken);
  /** @param {Record<string, unknown>} worktrees */
  const made = (worktrees) => ({ stands: poolStands({ says: { fields: POOL_FIELDS }, digest: 'd'.repeat(64), worktrees }) });
  machine.pool.change = ({ despite }) => {
    if (despite === undefined) {
      return { refused: { runs_at_work: { runs: [{ run: 'r-0123456789ab', why: 'own_tree' }] } } };
    }
    machine.pool.read = made({ ready: 1, preparing: true });
    return made({ ready: 0, preparing: true });
  };
  await page.clock.install();
  const form = await openForm(page, yw);
  await expect(form.getByText('This checkout has no pool yet')).toBeVisible();
  const root = form.getByRole('textbox', { name: 'Folder' });
  await expect(root).toHaveValue('');
  await expect(root).toHaveAttribute('placeholder', '/home/alice/widgets-worktrees');

  await form.getByRole('textbox', { name: 'How many worktrees' }).fill('3');
  await form.getByRole('textbox', { name: 'Make one ready' }).fill('./scripts/prepare');
  await form.getByRole('textbox', { name: 'Bring one back' }).fill('./scripts/reset');
  await form.getByRole('button', { name: 'Save' }).click();
  const inTheWay = form.getByRole('alert').filter({ hasText: 'r-0123456789ab' });
  await expect(inTheWay).toBeFocused();
  await expect(inTheWay).toContainText('work in trees of their own');
  await form.getByRole('button', { name: 'Save anyway' }).click();

  await expect(page.getByRole('status').filter({ hasText: 'Saved.' })).toBeVisible();
  await expect(worktrees(page)).toBeFocused();
  await expect(page.getByText('Worktrees are being prepared there. Ready so far: 0 of 3.')).toBeVisible();
  const wanted = { count: 3, prepare: './scripts/prepare', reset: './scripts/reset', idle: null, idle_after: null, root: null, prefix: null, base: null };
  expect(machine.pool.asked.map((ask) => [ask.seen, ask.wanted, ask.despite])).toEqual([
    ['c'.repeat(64), wanted, undefined], ['c'.repeat(64), wanted, ['r-0123456789ab']],
  ]);

  await page.clock.fastForward(10_000);
  await expect(page.getByText('Ready so far: 1 of 3.')).toBeVisible();
  machine.pool.read = made({ ready: 2, preparing: false });
  await page.clock.fastForward(10_000);
  await expect(page.getByText(/^Not ready: 1 of 3 worktrees.*yw worktree list$/)).toBeVisible();
  await expect(worktrees(page)).toBeFocused();
  await machine.stop();
});

test('on a phone a refused folder takes the focus, and worktrees that somebody holds are named with what releases them', async ({ page, yw }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const machine = await takesCommands(yw.url, yw.adminToken);
  const long = `/home/alice/${'x'.repeat(180)}`;
  machine.pool.read = { stands: poolStands({
    says: { fields: { ...POOL_FIELDS, prepare: { is: `./scripts/prepare ${'y'.repeat(180)}` }, idle: 'in_file', root: { is: long } } },
    worktrees: { ready: 3, preparing: false },
  }) };
  machine.pool.change = ({ wanted }) => ({ refused: wanted?.root === '../elsewhere'
    ? { held: { worktrees: [{ name: 'worktree3', field: 'root', holder: 'a session of bob since noon' }] } }
    : { field: { field: 'root', why: 'inside_checkout' } } });
  const form = await openForm(page, yw);
  await expect(form.getByRole('textbox', { name: 'Stop what one left running' })).toHaveCount(0);
  await expect(form.getByText('The file sets this in a way that this form does not show.')).toBeVisible();

  const root = form.getByRole('textbox', { name: 'Folder' });
  await expect(root).toHaveValue(long);
  await root.fill('./inside');
  await page.keyboard.press('Enter');
  await expect(root).toHaveAccessibleDescription(/cannot be the checkout or lie inside it/);
  await expect(root).toBeFocused();

  await root.fill('../elsewhere');
  await page.keyboard.press('Enter');
  const held = form.getByRole('alert').filter({ hasText: 'worktree3' });
  await expect(held).toBeFocused();
  await expect(held).toContainText('a session of bob since noon');
  await expect(held.getByText('yw worktree release worktree3', { exact: true })).toBeVisible();
  await expect(root).toHaveValue('../elsewhere');
  const widths = await page.evaluate(() => [document.documentElement.scrollWidth, document.documentElement.clientWidth]);
  expect(widths[0]).toBe(widths[1]);
  await machine.stop();
});
