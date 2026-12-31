// @ts-check
/**
 * What the branch of an item affects, in the window of the item, in a real browser against the real server
 * with published code: a person reads what the branch changes, who uses it and on what evidence, the
 * tests, the other items at the same places, and what is not known; picks another revision; and opens the
 * lines at the forge. It works from the keyboard and on a phone, an answer that fails is asked for again,
 * and the changes of a run say of which revision it is. Without published code there is no such section.
 */

import { expect, test } from './fixtures.js';
import { openItem, part, windowOf } from './item-window.js';
import { runOn, sendSteps, tellChanges } from './machine-api.js';
import { publishCode } from './publish-code.js';
import { seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';

/** @typedef {import('@playwright/test').Locator} Locator */

const SECTION = 'What it affects';
const RUN = 'r-0123456789ab';

/** The forge's page of a line. @param {string} commit @param {string} path @param {number} line */
const pageOf = (commit, path, line) => `https://github.com/acme/widgets/blob/${commit}/${path}#L${line}`;

/** How a page names a commit. @param {string} commit */
const short = (commit) => commit.slice(0, 8);

/** Alice's item in the seeded project, whose repository is published, and the commits. @param {import('./server-process.js').RunningServer} yw */
async function published(yw) {
  const { working } = await seedWidgets(yw);
  return { working, commits: await publishCode(yw) };
}

/** The section of alice's item, brought into view, which is when it is read. @param {import('@playwright/test').Page} page */
async function inView(page) {
  const section = part(windowOf(page, 'widgets#1'), SECTION);
  await section.scrollIntoViewIfNeeded();
  return section;
}

/** The part of a section that is about one changed definition. @param {Locator} section @param {string} name */
const changed = (section, name) => section.getByRole('list', { name: 'What changed' }).locator('details')
  .filter({ has: section.page().locator('summary b').getByText(name, { exact: true }) });

test('a person sees whom a branch affects, picks another revision, and opens the lines at the forge', async ({ page, yw }) => {
  const { working, commits } = await published(yw);
  await openItem(page, yw, working);
  const section = await inView(page);
  await expect(section).toContainText('2 definitions changed');
  await expect(section).toContainText(`Compared with ${short(commits.main)}. Looked at api.`);
  const revisions = section.getByRole('group', { name: 'Published revision of alice/1-rates' });
  await expect(revisions.getByRole('button', { name: `${short(commits.second)} newest` })).toHaveAttribute('aria-pressed', 'true');

  const apply = changed(section, 'Rate::apply');
  const unproven = apply.getByRole('list', { name: 'Possible' }).getByRole('listitem');
  await expect(unproven, 'the unproven use is open from the beginning').toHaveCount(1);
  await expect(unproven).toContainText('least');
  await expect(apply.getByRole('list', { name: 'Proven' })).toHaveCount(0);
  const round = changed(section, 'round');
  await round.locator('summary').click();
  await expect(round.getByRole('list', { name: 'Proven' })).toContainText('receipt');
  await expect(round.getByRole('list', { name: 'Tests' })).toContainText('a_whole_step_stays');
  await expect(section.getByRole('list', { name: 'Other items at the same places' })).toContainText('widgets#2');
  await expect(section.locator('.more-facts summary')).toContainText('not known, so a use may be missing');

  await page.context().route('https://github.com/**', (route) => route.fulfill({ contentType: 'text/plain', body: 'the forge' }));
  const opened = page.waitForEvent('popup');
  await unproven.getByRole('link', { name: 'src/checkout.rs:19' }).click();
  await expect(await opened).toHaveURL(pageOf(commits.main, 'src/checkout.rs', 19));

  await revisions.getByRole('button', { name: short(commits.first) }).click();
  await expect(section).toContainText('1 definition changed');
  await expect(revisions.getByRole('button', { name: short(commits.first) })).toHaveAttribute('aria-pressed', 'true');
  await expect(changed(section, 'Rate::apply')).toHaveCount(0);
  await expect(changed(section, 'round').getByRole('link', { name: 'src/billing/round.rs:2', exact: true }))
    .toHaveAttribute('href', pageOf(commits.first, 'src/billing/round.rs', 2));
});

test('the section is read from the keyboard, and fits a phone', async ({ page, yw }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const { working, commits } = await published(yw);
  await openItem(page, yw, working);
  const section = await inView(page);
  const round = changed(section, 'round');
  await round.locator('summary').focus();
  await page.keyboard.press('Enter');
  await expect(round.getByRole('list', { name: 'Proven' })).toBeVisible();
  await page.keyboard.press('Tab');
  await expect(round.getByRole('link').first()).toBeFocused();

  const older = section.getByRole('button', { name: short(commits.first) });
  await older.focus();
  await page.keyboard.press('Enter');
  await expect(section).toContainText('1 definition changed');
  await expect(older, 'the focus stays where the person is').toBeFocused();
  expect(await section.evaluate((element) => element.scrollWidth - element.clientWidth), 'nothing sticks out').toBeLessThanOrEqual(0);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
});

test('an answer that fails is said to have failed, and is asked for again', async ({ page, yw }) => {
  const { working } = await published(yw);
  const address = '**/ui/api/kanban/items/*/impact*';
  await page.route(address, (route) => route.abort());
  await openItem(page, yw, working);
  const section = await inView(page);
  await expect(section.getByRole('status')).toHaveText('What it affects could not be read.');
  await expect(section).not.toContainText('nothing uses');

  await page.unroute(address);
  await section.getByRole('button', { name: 'Try again' }).click();
  await expect(section).toContainText('2 definitions changed');
  await expect(section.getByRole('button', { name: 'Read again' })).toBeFocused();
});

test('the changes of a run show what its branch affects, and of which revision that is', async ({ page, yw }) => {
  const { working, commits } = await published(yw);
  await runOn(yw.url, yw.adminToken, working, RUN)({ state: 'implementing' });
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [{ kind: 'entered', state: 'implementing', round: 1, program: 'Some Agent' }]);
  await tellChanges(yw.url, yw.adminToken, RUN, '4ead'.repeat(10), [{
    path: 'src/billing/round.rs', kind: 'changed', added: 1, removed: 1, patch: { text: '@@ -1 +1 @@\n-old\n+new\n' },
  }]);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${working}/runs/${RUN}/changes`);
  const folded = page.locator('details.impact__folded');
  await expect(folded.locator('summary').first()).toContainText('2 definitions changed');
  await folded.locator('summary').first().click();
  await expect(folded).toContainText(`This is of ${short(commits.second)}, and the changes below are up to 4ead4ead.`);
});

test('a window has no such section while no code of its repository is published', async ({ page, yw }) => {
  const { working } = await seedWidgets(yw);
  const answered = page.waitForResponse('**/ui/api/kanban/items/*/impact*');
  await openItem(page, yw, working);
  const sheet = windowOf(page, 'widgets#1');
  await sheet.getByText('History', { exact: true }).scrollIntoViewIfNeeded();
  await (await answered).finished();
  await expect(part(sheet, SECTION)).toHaveCount(0);
});
