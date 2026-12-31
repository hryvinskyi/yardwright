// @ts-check
/**
 * The pictures of the help, drawn from the pages themselves: each scene on a server of its own, in the
 * light and in the dark colours, as `docs/guide/images/<name>-light.webp` and `-dark.webp`. All of them have
 * one size, twice that of the place they are shown in. Nothing compares them: whoever changes a page that a
 * picture shows draws them again and looks at them.
 */

import { mkdir, writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';

import { expect, test } from './fixtures.js';
import { askFromRun, listenForRuns, startRun, sendSteps, tellChanges } from './machine-api.js';
import { CHECKOUT, MACHINE } from './run-machine.js';
import { setUp } from './setup-machine.js';
import { signIn } from './sign-in.js';
import { applySettings, claimFrom, describeItem, handToQa, holdForDecision, importItems, startReview, widgetsSettings } from './yw-api.js';

/** @typedef {import('@playwright/test').Page} Page */
/** @typedef {import('@playwright/test').Locator} Locator */
/** @typedef {import('./server-process.js').RunningServer} RunningServer */

const FOLDER = fileURLToPath(new URL('../../docs/guide/images/', import.meta.url));

/** The size of every picture, in its own dots. */
const SIZE = Object.freeze({ width: 1472, height: 920 });

/** How hard a picture is pressed, of 100. */
const QUALITY = 82;

/** The most that one picture may weigh, in bytes. */
const HEAVIEST = 150 * 1024;

const RUN = 'r-00000000000a';

/**
 * A scene: how wide a piece of the page the picture shows, what is done before it is taken, and the element
 * whose top left corner the piece begins at, a little before it; the page's own corner without one.
 * @typedef {{ width: number, arrange: (page: Page, yw: RunningServer) => Promise<Locator | null> }} Scene
 */

/** @param {readonly number[]} ids @param {number} at */
function idAt(ids, at) {
  const id = ids[at];
  if (id === undefined) {
    throw new Error('the import created fewer items than asked');
  }
  return id;
}

/** The project of the pictures, with one item ready to be taken. @param {RunningServer} yw */
async function oneItem(yw) {
  await applySettings(yw.url, yw.adminToken, widgetsSettings());
  const [id] = await importItems(yw.url, yw.adminToken, [{ ref: 'gh:acme/widgets#42', title: 'Charge a late fee once', priority: 1, areas_hint: ['api:billing'] }]);
  const item = idAt(id === undefined ? [] : [id], 0);
  await describeItem(yw.url, yw.adminToken, item, 'An invoice that is overdue gets one late fee, however often the job runs.');
  return item;
}

/** @type {Readonly<Record<string, Scene>>} */
const SCENES = Object.freeze({
  board: {
    width: 1200,
    async arrange(page, yw) {
      const { url, adminToken: alice, memberToken: bob } = yw;
      await applySettings(url, alice, widgetsSettings());
      const ids = await importItems(url, alice, [
        { ref: 'gh:acme/widgets#42', title: 'Charge a late fee once', priority: 1 },
        { ref: 'gh:acme/widgets#43', title: 'Search invoices by customer', priority: 2 },
        { ref: 'gh:acme/widgets#44', title: 'Export the orders of a month', priority: 1 },
        { ref: 'gh:acme/widgets#45', title: 'Round the invoice totals', priority: 2 },
        { ref: 'gh:acme/widgets#46', title: 'Refund the duplicate charges', priority: 0 },
        { ref: 'gh:acme/widgets#47', title: 'Send the reminder a day earlier', priority: 2 },
        { ref: 'gh:acme/widgets#48', title: 'Show the tax on each line', priority: 1 },
        { ref: 'gh:acme/widgets#49', title: 'Remove the old price list', priority: 3 },
      ]);
      await (await startRun(url, alice, idAt(ids, 2), MACHINE.host, 'r-00000000000b'))({ state: 'implementing' });
      await (await startRun(url, alice, idAt(ids, 3), MACHINE.host, 'r-00000000000c'))({ state: 'checking', checks: { passed: 2, total: 5 } });
      await claimFrom(url, bob, idAt(ids, 4), 'bob-desk', {});
      await startReview(url, bob, idAt(ids, 4), 'acme/widgets#12');
      await claimFrom(url, alice, idAt(ids, 5), 'alice-laptop', {});
      await askFromRun(url, alice, idAt(ids, 5), RUN, 'Which day counts?');
      await claimFrom(url, bob, idAt(ids, 6), 'bob-desk', {});
      await handToQa(url, bob, idAt(ids, 6), 'acme/widgets#14');
      await holdForDecision(url, alice, idAt(ids, 7), 'Who still uses it?');
      await page.goto(`${url}/ui/kanban`);
      await page.locator('[data-rail-fold="folded"]').click();
      await expect(page.getByRole('region', { name: 'QA' })).toContainText('Show the tax on each line');
      return null;
    },
  },
  claim: {
    width: 736,
    async arrange(page, yw) {
      const item = await oneItem(yw);
      const reviewer = { ready: { program: 'Other Agent', effort: 'high' } };
      const agents = { usual: { ready: { implementer: { program: 'Some Agent', model: 'example-1' }, reviewer } }, profiles: {} };
      await listenForRuns(yw.url, yw.adminToken, CHECKOUT, MACHINE, { agents });
      await page.goto(`${yw.url}/ui/kanban/items/${item}`);
      await page.getByRole('button', { name: 'Claim it…' }).click();
      const form = page.getByRole('dialog', { name: 'Claim widgets#42' });
      await form.getByRole('radio', { name: /^My agents/ }).check();
      return form;
    },
  },
  question: {
    width: 860,
    async arrange(page, yw) {
      const item = await oneItem(yw);
      await claimFrom(yw.url, yw.adminToken, item, MACHINE.host, {});
      const asked = '1. From which day is an invoice overdue?\n   a) From its due date\n   b) From the day after it';
      await askFromRun(yw.url, yw.adminToken, item, RUN, `Run ${RUN} asks:\n${asked}\n\nAnswer with: yw run answer ${RUN} "<your answer>"\n\nQuestion turn 1.`);
      await page.goto(`${yw.url}/ui/questions`);
      await page.getByRole('radio', { name: 'From the day after it' }).check();
      return page.locator('.question');
    },
  },
  remark: {
    width: 900,
    async arrange(page, yw) {
      const item = await oneItem(yw);
      const report = await startRun(yw.url, yw.adminToken, item, MACHINE.host, RUN);
      await report({ state: 'implementing' });
      await sendSteps(yw.url, yw.adminToken, RUN, 1, [{ kind: 'entered', state: 'implementing', round: 1, program: 'Some Agent' }]);
      await tellChanges(yw.url, yw.adminToken, RUN, '4ead'.padEnd(40, '0'), [{
        path: 'src/billing/fees.rs',
        kind: 'changed',
        added: 4,
        removed: 1,
        patch: {
          text: [
            '@@ -8,4 +8,7 @@ fn late_fee(invoice: &Invoice, now: Date) -> Money',
            '     let rate = invoice.rate();',
            '     let days = overdue(invoice.due(), now);',
            '-    rate * days',
            '+    if days == 0 || invoice.has_late_fee() {',
            '+        return Money::ZERO;',
            '+    }',
            '+    rate * days',
            ' }',
            '',
          ].join('\n'),
        },
      }]);
      await page.goto(`${yw.url}/ui/kanban/items/${item}/runs/${RUN}/changes`);
      const file = page.getByRole('region', { name: 'src/billing/fees.rs' });
      await file.getByRole('button', { name: /^Remark on added line 10/ }).click();
      await file.getByRole('textbox', { name: 'Remark on line 10' }).fill('Leave the days of grace out as well.');
      return file;
    },
  },
  machine: {
    width: 860,
    async arrange(page, yw) {
      await applySettings(yw.url, yw.adminToken, widgetsSettings());
      const machine = await setUp(yw.url, yw.adminToken);
      machines.push(machine.stop);
      await page.goto(`${yw.url}/ui/settings`);
      await page.getByRole('button', { name: 'Change how runs work on alice-laptop · api' }).click();
      const form = page.getByRole('form', { name: 'How runs work there' });
      await expect(form).toBeVisible();
      return page.getByRole('region', { name: 'My machines' });
    },
  },
});

/** What ends the machines that a scene started. @type {(() => Promise<void>)[]} */
const machines = [];

test.afterEach(async () => {
  await Promise.all(machines.splice(0).map((stop) => stop()));
});

for (const [name, { width, arrange }] of Object.entries(SCENES)) {
  for (const colorScheme of /** @type {const} */ (['light', 'dark'])) {
    test(`${name}, ${colorScheme}`, async ({ yw, browser }) => {
      const viewport = { width: 1200, height: 750 };
      const context = await browser.newContext({ viewport, colorScheme, reducedMotion: 'reduce' });
      const page = await context.newPage();
      await signIn(page, yw.url, yw.adminToken);
      const begins = await arrange(page, yw);
      await page.evaluate(async () => {
        if (document.activeElement instanceof HTMLElement) {
          document.activeElement.blur();
        }
        await document.fonts.ready;
      });
      await begins?.evaluate((element) => element.scrollIntoView({ block: 'start' }));
      const box = await begins?.boundingBox() ?? { x: 0, y: 0, width, height: 0 };
      const height = width * SIZE.height / SIZE.width;
      const inside = (/** @type {number} */ from, /** @type {number} */ span, /** @type {number} */ all) => Math.max(0, Math.min(from, all - span));
      const clip = {
        x: inside(box.x + box.width / 2 - width / 2, width, viewport.width),
        y: inside(box.y - 16, height, viewport.height),
        width,
        height,
        scale: SIZE.width / width,
      };
      const browserPage = await context.newCDPSession(page);
      const { data } = await browserPage.send('Page.captureScreenshot', { format: 'webp', quality: QUALITY, clip });
      const picture = Buffer.from(data, 'base64');
      expect(picture.byteLength, 'the weight of the picture').toBeLessThan(HEAVIEST);
      await mkdir(FOLDER, { recursive: true });
      await writeFile(`${FOLDER}${name}-${colorScheme}.webp`, picture);
      await context.close();
    });
  }
}
