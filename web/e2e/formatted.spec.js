// @ts-check
/**
 * A text with marks as the board shows it, in a real browser against the real server: the description of
 * an item has its headings, lists and code without the marks, the form that changes it has the text as it
 * was typed, and markup and pictures of others do nothing. The same text looks the same wherever the board
 * shows it. A step that was cut inside a block of code is code on both sides of the cut. Long lines never
 * make the page wider, and a line of code is scrolled with the keys. A link in a form leaves the form open.
 */

import { expect, test } from './fixtures.js';
import { part, windowOf } from './item-window.js';
import { listenForRuns, sayToRun, sendSteps, startRun } from './machine-api.js';
import { seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';
import { CHECKOUTS, describeItem, writeNote } from './yw-api.js';

/** @typedef {import('@playwright/test').Page} Page */
/** @typedef {import('./server-process.js').RunningServer} RunningServer */

const RUN = 'r-0123456789ab';
const MAC = { id: '00000000000000000000000000000a11', host: 'alice-mac' };

const TEXT = [
  '## What to write',
  'Rows are **exact**, see [docs](https://example.com/a) and ![shot](https://example.com/a.png).',
  '',
  '- one row for an `order`',
  '  - and its lines',
  '- a total',
  '',
  '```js',
  'if (total) {',
  '    round(total);',
  '}',
  '```',
  '> Half up?',
  '',
  '<img src=x onerror=alert(1)>',
].join('\n');

/** What a formatted text is shown in. @param {import('@playwright/test').Locator} place */
const shownIn = (place) => place.locator('.fmt');

/**
 * Signs alice in and opens the window of an item, or of a run of it.
 * @param {Page} page
 * @param {RunningServer} yw
 * @param {number} item
 * @param {string} [run]
 */
async function openAsAlice(page, yw, item, run) {
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/kanban/items/${item}${run === undefined ? '' : `/runs/${run}`}`);
}

/** Opens the form that gives an item to agents, once a machine listens. @param {Page} page @param {RunningServer} yw */
async function openClaim(page, yw) {
  await listenForRuns(yw.url, yw.adminToken, CHECKOUTS.alice, MAC);
  await windowOf(page, 'widgets#3').getByRole('button', { name: 'Claim it…' }).click();
  return page.getByRole('dialog', { name: 'Claim widgets#3', exact: true });
}

/** What the claim form says the agents work by. @param {import('@playwright/test').Locator} form */
const briefIn = (form) => form.getByRole('region', { name: 'What your agents will work by' });

test('a description is shown with its marks drawn, loads nothing from elsewhere, and is changed as it was typed', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  /** @type {string[]} */
  const loaded = [];
  page.on('request', (request) => loaded.push(new URL(request.url()).hostname));
  await openAsAlice(page, yw, queued);
  const description = part(windowOf(page, 'widgets#3'), 'Description');
  await expect(description).toContainText('Nobody described it yet.');

  await describeItem(yw.url, yw.adminToken, queued, TEXT);
  const shown = shownIn(description);
  await expect(shown).toHaveText([
    'What to write', 'Rows are exact, see docs and shot.', 'one row for an order', 'and its lines', 'a total',
    'if (total) {\n    round(total);\n}', 'Half up?', '<img src=x onerror=alert(1)>',
  ].join(''));
  await expect(shown.getByRole('heading', { name: 'What to write' })).toBeVisible();
  await expect(shown.locator('strong')).toHaveText('exact');
  await expect(shown.locator('p code')).toHaveText('order');
  await expect(shown.locator('li li')).toHaveText('and its lines');
  await expect(shown.locator('li').first()).toHaveCSS('list-style-type', 'disc');
  expect(await shown.getByRole('group', { name: 'Code' }).innerText()).toBe('if (total) {\n    round(total);\n}');
  await expect(shown.locator('blockquote')).toHaveText('Half up?');

  const docs = shown.getByRole('link', { name: 'docs' });
  await expect(docs).toHaveAttribute('target', '_blank');
  await expect(docs).toHaveAttribute('rel', /\bnoopener\b/);
  await expect(docs, 'words that name no address are seen to be a link').toHaveCSS('text-decoration-line', 'underline');
  await expect(shown.getByRole('link', { name: 'shot' })).toHaveAttribute('href', 'https://example.com/a.png');
  await expect(shown.locator('img')).toHaveCount(0);
  expect(loaded).toContain(new URL(yw.url).hostname);
  expect(loaded).not.toContain('example.com');

  await description.getByRole('button', { name: 'Edit' }).click();
  await expect(page.getByLabel('Description')).toHaveValue(TEXT);
});

test('the same text looks the same in a comment, in the form for agents, in what waits for an agent and in its steps', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await describeItem(yw.url, yw.adminToken, queued, TEXT);
  await writeNote(yw.url, yw.adminToken, queued, TEXT);
  await openAsAlice(page, yw, queued);
  const sheet = windowOf(page, 'widgets#3');
  const description = shownIn(part(sheet, 'Description'));
  await expect(description.locator('strong')).toHaveText('exact');
  const drawn = await description.innerHTML();
  /** @param {import('@playwright/test').Locator} place */
  const expectSame = async (place) => {
    await expect(place).toBeVisible();
    expect(await place.innerHTML()).toBe(drawn);
  };

  await expectSame(shownIn(part(sheet, 'Comments')));
  await expectSame(shownIn(briefIn(await openClaim(page, yw))));

  const report = await startRun(yw.url, yw.adminToken, queued, 'alice-laptop', RUN);
  await report({ state: 'implementing' });
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [{ kind: 'said', text: { start: TEXT } }, { kind: 'told', text: { start: TEXT } }]);
  await sayToRun(yw.url, yw.adminToken, RUN, 'w-1', TEXT);
  await page.goto(`${yw.url}/ui/kanban/items/${queued}/runs/${RUN}`);
  const steps = page.getByRole('region', { name: 'Steps' }).locator('.entry');
  await expectSame(shownIn(steps.filter({ hasNotText: 'You said' })));
  await expectSame(shownIn(steps.filter({ hasText: 'You said' })));
  await expectSame(shownIn(page.getByRole('group', { name: 'Tell the agent' })));
});

test('a step cut inside a block of code is code on both sides, and one that begins with an indent keeps it', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  const report = await startRun(yw.url, yw.adminToken, queued, 'alice-laptop', RUN);
  await report({ state: 'implementing' });
  await sendSteps(yw.url, yw.adminToken, RUN, 1, [
    { kind: 'said', text: { start: '```\nfirst', left_out: 4000, end: '**last**\n```\nIt *passes*.' } },
    { kind: 'said', text: { start: '\n  - one\n  - two\n' } },
  ]);
  await openAsAlice(page, yw, queued, RUN);
  const steps = shownIn(page.getByRole('region', { name: 'Steps' }));

  await expect(steps.first()).toHaveText('first… 4 KB left out …**last**It passes.');
  await expect(steps.first().getByRole('group', { name: 'Code' })).toHaveText(['first', '**last**']);
  await expect(steps.last().locator('> ul > li')).toHaveText(['one', 'two']);
});

test('on a phone a long line of code is scrolled in its block with the keys, and nothing else is wider than the screen', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await describeItem(yw.url, yw.adminToken, queued, `- \`${'a'.repeat(90)}\` ${'b'.repeat(90)}\n\n\`\`\`\n${'c'.repeat(300)}\n\`\`\``);
  await page.setViewportSize({ width: 390, height: 844 });
  await openAsAlice(page, yw, queued);
  const description = part(windowOf(page, 'widgets#3'), 'Description');
  const code = description.getByRole('group', { name: 'Code' });
  await expect(code).toBeVisible();
  const wider = await code.evaluate((block) => {
    const around = [];
    for (let place = block.parentElement; place !== null; place = place.parentElement) {
      if (place.scrollWidth > place.clientWidth) {
        around.push(`${place.tagName} ${place.className}`);
      }
    }
    return around;
  });
  expect(wider).toEqual([]);

  await description.getByRole('button', { name: 'Edit' }).focus();
  await page.keyboard.press('Tab');
  await expect(code).toBeFocused();
  await page.keyboard.press('ArrowRight');
  await expect.poll(() => code.evaluate((block) => block.scrollLeft)).toBeGreaterThan(0);
});

test('a link in what the agents will work by opens beside the form, which stays as it was filled in', async ({ page, yw }) => {
  const { queued } = await seedWidgets(yw);
  await describeItem(yw.url, yw.adminToken, queued, 'It touches api:search too.');
  await openAsAlice(page, yw, queued);
  const form = await openClaim(page, yw);
  await form.getByText('More about its pull request').click();
  await form.getByRole('textbox', { name: 'Base branch' }).fill('next');

  const opened = page.waitForEvent('popup');
  await briefIn(form).getByRole('link', { name: 'api:search' }).click();
  await (await opened).close();
  await expect(form.getByRole('textbox', { name: 'Base branch' })).toHaveValue('next');
});
