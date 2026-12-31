// @ts-check
/**
 * Having a machine listen no more, and look itself over, in a real browser against the real server; the machine is
 * played by the calls it makes. Before the person agrees the page names what goes on, what rests and what waits for
 * the machine, and a request that waits is withdrawn there. The machine found wanting says first what stops its
 * runs. What to do about a computer that was lost differs for an admin and for a member.
 */

import { expect, serverBinary, test } from './fixtures.js';
import { startRun } from './machine-api.js';
import { MACHINE } from './run-machine.js';
import { CODE, takesCommands } from './sealed-machine.js';
import { startServer } from './server-process.js';
import { setUp } from './setup-machine.js';
import { signIn } from './sign-in.js';
import { applySettings, importItems, widgetsSettings } from './yw-api.js';

/** The machine as each button names it. */
const NAMED = `${MACHINE.host} · api`;

test('a person sees what goes on and what waits before a machine listens no more, and which yw it has', async ({ page }) => {
  const yw = await startServer(serverBinary(), { YW_LATEST_CLIENT: '99.0.0' });
  try {
    const { url, adminToken: token } = yw;
    await applySettings(url, token, widgetsSettings());
    const [waits, works] = await importItems(url, token, [
      { ref: 'gh:acme/widgets#42', title: 'Export orders as CSV', priority: 1, areas_hint: ['api:billing'] },
      { ref: 'gh:acme/widgets#43', title: 'Weigh a parcel', priority: 1 },
    ]);
    const report = await startRun(url, token, works ?? 0, MACHINE.host, 'r-0123456789ab');
    await report({ state: 'implementing', machine: MACHINE });
    const machine = await setUp(url, token);
    machine.program = 'yw/98.1.0 (some-system)';
    machine.says = { shows_setup: true, ends_and_checks: true, room: 0 };
    await signIn(page, url, token);
    await page.goto(`${url}/ui/kanban/items/${waits}`);
    await page.getByRole('dialog', { name: 'Item widgets#42' }).getByRole('button', { name: 'Claim it…' }).click();
    const claim = page.getByRole('dialog', { name: 'Claim widgets#42' });
    await claim.getByRole('radio', { name: NAMED }).check();
    await claim.getByRole('button', { name: 'Claim', exact: true }).click();
    await expect(claim).toHaveCount(0);

    await page.goto(`${url}/ui/settings`);
    await expect(page.getByText('yw 98.1.0 · 99.0.0 is out. To get it, run there: yw self-update')).toBeVisible();
    await page.getByRole('button', { name: `Stop listening on ${NAMED}` }).click();
    const window = page.getByRole('group', { name: `Stop listening on ${NAMED}?` });
    await expect(window).toBeFocused();
    await expect(window).toContainText('1 run at work on alice-laptop goes on to its end.');
    await expect(window).toContainText('Start a run: widgets#42 Export orders as CSV');
    await window.getByRole('button', { name: 'Withdraw: Start a run, widgets#42' }).click();
    await expect(window.getByText('These requests wait for it.')).toHaveCount(0);
    await expect(window).toBeFocused();

    await window.getByRole('button', { name: 'Stop listening' }).click();
    const said = page.getByRole('status').filter({ hasText: `${NAMED} listens no more.` });
    await expect(said).toContainText('yw run listen');
    await expect(said).toBeFocused();
    await expect(page.getByRole('heading', { name: NAMED })).toHaveCount(0);
    await machine.stop();
  } finally {
    await yw.stop();
  }
});

test('a machine looks itself over for whoever has its code, and says first what stops its runs', async ({ page, yw }) => {
  const machine = await takesCommands(yw.url, yw.adminToken);
  machine.says = { shows_setup: true, takes_commands: true, ends_and_checks: true };
  machine.parts = [
    { part: 'sign_in', standing: 'unseen', why: 'The credential store did not give the token in time.' },
    { part: 'hooks', standing: 'absent' },
    { part: 'program', name: 'git', standing: 'fit' },
    { part: 'program', name: 'gh', standing: 'amiss' },
    { part: 'agent', agent: { role: 'implementer' }, standing: 'amiss', why: 'Some Agent is not installed.' },
    { part: 'agent', agent: { role: 'reviewer', profile: 'quick' }, standing: 'amiss', why: 'None of its programs is installed.' },
    { part: 'agent', agent: { role: 'implementer', profile: 'careful' }, standing: 'amiss' },
    { part: 'forge_sign_in', standing: 'amiss' },
    { part: 'pool', standing: 'amiss' },
    { part: 'checks', count: 3, standing: 'unseen' },
  ];
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/settings`);
  await page.getByRole('button', { name: `Check what a run needs on ${NAMED}` }).click();
  await expect(page.getByRole('textbox', { name: 'Code from the terminal of yw run listen' })).toBeFocused();
  await page.keyboard.type(CODE);
  await page.keyboard.press('Enter');
  const sum = page.getByRole('status').filter({ hasText: '6 things stop its runs.' });
  await expect(sum).toBeFocused();
  const card = page.getByRole('listitem').filter({ has: page.getByRole('heading', { name: NAMED }) });
  await expect(card.getByRole('heading', { level: 4 })).toHaveText(['This stops its runs', 'Only a run shows this', 'This is in order', 'Not there, and a run can do without it']);
  await expect(card).toContainText('Review: no agent · quickNone of its programs is installed.');
  await expect(card).toContainText('This stops only the runs that have a review and are started with the profile quick.');
  await expect(card).toContainText('Some Agent is not installed.This stops only the runs that name no profile.');
  await expect(card).toContainText('YW_OFF is set there, which switches them off for the agents you start yourself.');
  await expect(card).toContainText('ghIt is not installed there.This stops only the runs that open a pull request.');
  await expect(card).toContainText('gh is not signed in there. Sign it in there: gh auth loginThis stops only the runs that open a pull request.');
  await expect(card).toContainText('carefulThe machine did not say why. Close this to read it on the card of the machine.');
  await expect(card).toContainText('Where its runs workThe machine did not say why. Read it there: yw run preflight');
  await expect(card).toContainText('Sign-in to this serverThe credential store did not give the token in time.');
  await expect(card).not.toContainText('yw is not signed in there.');

  machine.parts = machine.parts.filter(({ standing }) => standing !== 'amiss');
  await card.getByRole('button', { name: 'Check again' }).click();
  await expect(card.getByRole('status').filter({ hasText: 'Nothing that was found stops a run there.' })).toBeVisible();
  await machine.stop();
});

test('who lost a computer is told how to cut it off: an admin by themself, a member through an admin', async ({ page, yw }) => {
  const opens = page.getByRole('button', { name: 'A computer was lost or stolen…' });
  const told = page.getByRole('group', { name: 'A computer was lost or stolen' });
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/settings`);
  await opens.click();
  await expect(told.getByText('yw admin token rotate alice', { exact: true })).toBeVisible();
  await expect(told).toContainText('yw-server admin token rotate widgets alice');
  await told.getByRole('button', { name: 'Close' }).click();
  await expect(opens).toBeFocused();

  await signIn(page, yw.url, yw.memberToken);
  await page.goto(`${yw.url}/ui/settings`);
  await opens.click();
  await expect(told).toContainText('An admin makes it');
  await expect(told).toContainText('yw admin token rotate bob');
});
