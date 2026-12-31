// @ts-check
/**
 * How a change looks, in the window of its item, in a real browser against the real server: the pictures
 * of a run's story in pairs under their captions, what is said where one is not there, and each opened
 * large, from the keyboard as well.
 */

import { expect, test } from './fixtures.js';
import { holdBack } from './hold-back.js';
import { openItem, part, windowOf } from './item-window.js';
import { runOn, sendPicture } from './machine-api.js';
import { pageShot } from './pictures.js';
import { seedWidgets } from './seed.js';

/** @typedef {import('@playwright/test').Page} Page */
/** @typedef {import('@playwright/test').Locator} Locator */
/** @typedef {import('./pictures.js').Picture} Picture */
/** @typedef {NonNullable<import('./machine-api.js').RunStory['views']>} Views */

const BASE = 'b'.repeat(40);
const WORK = 'c'.repeat(40);

/** A long page before the change and after it, and a small picture of something new. */
const OLD_CART = pageShot(640, 2400, [190, 60, 60], BASE);
const NEW_CART = pageShot(640, 2600, [40, 120, 90], WORK);
const NEW_BILL = pageShot(480, 200, [60, 80, 190], WORK);

/** @type {Views[number]} */
const CART = { name: 'cart', caption: 'The total is under the last line', before: OLD_CART.named, after: NEW_CART.named };
/** @type {Views[number]} */
const BILL = { name: 'bill', caption: 'The bill has a number', after: NEW_BILL.named };

/** Where every picture of a run's story is read. */
const PICTURES = '**/ui/runs/*/pictures/*';

/**
 * Reports bob's run on the item in review with a story that shows these views, and sends these pictures.
 * @param {import('./server-process.js').RunningServer} yw
 * @param {number} item
 * @param {string} run
 */
function telling(yw, item, run) {
  const report = runOn(yw.url, yw.memberToken, item, run);
  /** @param {{ title?: string, views?: Views, no_views?: string }} looks @param {readonly Picture[]} [sent] @param {string} [state] */
  return async ({ title = 'Round the bill', ...looks }, sent = [], state = 'waiting_for_person') => {
    await report({
      state,
      story: { title, why: 'Cents get lost.', changes: ['The sum is exact.'], checks: ['tests'], pull: 'acme/widgets#12', shared: true, ...looks },
    });
    for (const picture of sent) {
      await sendPicture(yw.url, yw.memberToken, run, picture);
    }
  };
}

/** The part of the window that tells the newest story. @param {Page} page */
const change = (page) => part(windowOf(page, 'widgets#2'), 'Change');

/** What stands under a caption. @param {Locator} place @param {string} caption */
const view = (place, caption) => place.getByRole('figure').filter({ hasText: caption });

/** @param {Page} page */
const viewer = (page) => page.locator('dialog.viewer');

/** How wide the picture in a place really is; 0 until it came. @param {Locator} place */
const widthOf = (place) => place.locator('img').evaluate((image) => (image instanceof HTMLImageElement ? image.naturalWidth : 0));

test('each view shows how it looked and how it looks, and says why where a picture is not there', async ({ page, yw }) => {
  const { review } = await seedWidgets(yw);
  await telling(yw, review, 'r-00000000000b')({
    views: [
      CART,
      BILL,
      { name: 'mail', caption: 'The mail names the total', missing: 'The command ended with 1' },
      { name: 'list', caption: 'The orders in a list', after: pageShot(300, 300, [0, 0, 0], WORK).named },
    ],
  }, [OLD_CART, NEW_CART, NEW_BILL]);

  await openItem(page, yw, review);
  const told = change(page);
  await expect(told.getByRole('term')).toHaveText(['Why', 'What changed', 'How it looks', 'Checked', 'Pull request']);
  await expect(told.getByRole('figure')).toHaveCount(4);

  const cart = view(told, CART.caption);
  for (const [name, width] of /** @type {const} */ ([['Before', 640], ['After', 640]])) {
    const frame = cart.getByRole('button', { name: `${name}: ${CART.caption}`, exact: true });
    await frame.scrollIntoViewIfNeeded();
    await expect.poll(() => widthOf(frame)).toBe(width);
  }
  await expect(cart).toContainText('bbbbbbb');
  const bill = view(told, BILL.caption);
  await expect(bill.getByRole('button')).toHaveCount(1);
  await expect(bill).toContainText('New, or not shown before');
  const [frame, picture] = await Promise.all([bill.getByRole('button'), bill.locator('img')].map((one) => one.boundingBox()));
  expect((picture?.y ?? 0) - (frame?.y ?? 0), 'a picture lower than its frame stands at the top of it').toBeLessThan(2);
  await expect(cart).not.toContainText('New, or not shown before');

  await expect(view(told, 'The mail names the total')).toContainText('The command ended with 1');
  const list = view(told, 'The orders in a list');
  await expect(list).toContainText('It has not come from the machine yet');
  await expect(list.getByRole('button')).toHaveCount(0);
});

test('from the keyboard a picture opens large, goes to the other side and down to its end, and is saved under its name', async ({ page, yw }) => {
  const { review } = await seedWidgets(yw);
  await telling(yw, review, 'r-00000000000b')({ views: [CART, BILL] }, [OLD_CART, NEW_CART, NEW_BILL]);
  await openItem(page, yw, review);
  const cart = view(change(page), CART.caption);
  await cart.getByRole('button', { name: /^Before/ }).focus();
  await page.keyboard.press('Enter');
  const large = viewer(page);
  await expect(large.getByRole('img', { name: `Before: ${CART.caption}` })).toBeVisible();
  await expect(large).toContainText('1 of 3');
  await page.keyboard.press('ArrowRight');
  await expect(large.getByRole('img', { name: `After: ${CART.caption}` })).toBeVisible();
  await expect.poll(() => widthOf(large)).toBe(640);

  const saving = page.waitForEvent('download');
  await large.getByRole('link', { name: 'Download' }).press('Enter');
  expect((await saving).suggestedFilename()).toBe('cart-after.png');

  await large.getByRole('button', { name: 'Close' }).focus();
  await page.keyboard.press('Tab');
  await page.keyboard.press('End');
  await expect.poll(async () => {
    const [picture, whole] = await Promise.all([large.getByRole('img').boundingBox(), large.boundingBox()]);
    return picture !== null && whole !== null && picture.height > whole.height && picture.y + picture.height <= whole.y + whole.height;
  }, { message: 'the end of the page is in sight' }).toBe(true);

  await page.keyboard.press('ArrowRight');
  await expect(large.getByRole('img', { name: `After: ${BILL.caption}` })).toBeVisible();
  await page.keyboard.press('ArrowLeft');
  await expect(large.getByRole('img', { name: `After: ${CART.caption}` })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(large).toHaveCount(0);
  await expect(cart.getByRole('button', { name: /^After/ })).toBeFocused();
});

test('a picture that does not load says so in its frame and large, and a press beside it closes it', async ({ page, yw }) => {
  const { review } = await seedWidgets(yw);
  await telling(yw, review, 'r-00000000000b')({ views: [CART] }, [OLD_CART, NEW_CART]);
  await page.route(`**/pictures/${OLD_CART.named.sha256}`, (route) => route.fulfill({ status: 503, body: '' }));
  await openItem(page, yw, review);
  const frame = change(page).getByRole('button', { name: `Before: ${CART.caption}` });
  await expect(frame).toHaveText('The picture could not be shown.');
  await frame.click();
  await expect(viewer(page)).toContainText('The picture could not be shown. Download it to look at it.');
  await page.keyboard.press('ArrowRight');
  await expect(viewer(page).getByRole('img', { name: `After: ${CART.caption}` })).toBeVisible();
  await page.mouse.click(4, 4);
  await expect(viewer(page)).toHaveCount(0);
  await expect(change(page).getByRole('button', { name: `After: ${CART.caption}` })).toBeFocused();
});

test('a picture the story stops showing while somebody looks at it stays, with word of it, until they go on', async ({ page, yw }) => {
  const { review } = await seedWidgets(yw);
  const tell = telling(yw, review, 'r-00000000000b');
  await tell({ views: [CART, BILL] }, [OLD_CART, NEW_CART, NEW_BILL]);
  await openItem(page, yw, review);
  await change(page).getByRole('button', { name: `After: ${CART.caption}` }).click();
  const large = viewer(page);
  await expect(large.getByRole('link', { name: 'Download' })).toBeVisible();
  await tell({ views: [BILL] });
  await expect(large).toContainText('The story does not show this picture any more.');
  await expect(large.getByRole('link', { name: 'Download' })).toHaveCount(0);
  await expect(large.getByRole('img', { name: `After: ${CART.caption}` })).toBeVisible();
  await large.getByRole('button', { name: 'Next picture' }).click();
  await expect(large.getByRole('img', { name: `After: ${BILL.caption}` })).toBeVisible();
  await expect(large).not.toContainText('any more');
});

test('the folded story of an earlier run shows the same, and asks for its pictures once it is unfolded', async ({ page, yw }) => {
  const { review } = await seedWidgets(yw);
  await telling(yw, review, 'r-00000000000a')({ title: 'Round by hand', views: [CART] }, [OLD_CART, NEW_CART], 'rejected');
  await telling(yw, review, 'r-00000000000b')({ views: [], no_views: 'Only a <b>log line</b> changed.' });
  /** @type {string[]} */
  const asked = [];
  page.on('request', (request) => {
    if (request.url().includes('/pictures/')) {
      asked.push(request.url());
    }
  });
  await openItem(page, yw, review);
  await expect(change(page).getByRole('definition').nth(2)).toHaveText('Only a <b>log line</b> changed.');
  const runs = part(windowOf(page, 'widgets#2'), 'Run');
  await runs.getByText('1 earlier run').click();
  await expect(runs.getByText('What it changed')).toBeVisible();
  expect(asked).toEqual([]);
  await runs.getByText('What it changed').click();
  const frame = view(runs, CART.caption).getByRole('button', { name: `After: ${CART.caption}` });
  await frame.scrollIntoViewIfNeeded();
  await expect.poll(() => widthOf(frame)).toBe(640);
});

test('on a phone the frames stand one under the other, nothing is wider than the window, and nothing moves when a picture comes', async ({ page, yw }) => {
  const { review } = await seedWidgets(yw);
  const caption = 'w'.repeat(120);
  await telling(yw, review, 'r-00000000000b')({ views: [{ ...CART, caption }] }, [OLD_CART, NEW_CART]);
  await page.setViewportSize({ width: 390, height: 844 });
  const release = await holdBack(page, PICTURES);
  await openItem(page, yw, review);
  const looks = view(change(page), caption);
  const after = looks.getByRole('button', { name: /^After/ });
  await after.scrollIntoViewIfNeeded();
  const boxes = () => Promise.all([looks, looks.getByRole('button', { name: /^Before/ }), after].map((one) => one.boundingBox()));
  const waiting = await boxes();
  expect(await widthOf(after)).toBe(0);
  release();
  await expect.poll(() => widthOf(after)).toBe(640);
  expect(await boxes()).toEqual(waiting);
  const [, first, second] = waiting;
  expect(second?.x).toBe(first?.x);
  expect(second?.y).toBeGreaterThan((first?.y ?? 0) + (first?.height ?? 0));
  await after.click();
  await expect(viewer(page).getByRole('img')).toBeVisible();
  const wide = await page.locator('.sheet, .sheet__body, .viewer, .viewer__in').evaluateAll((all) => all.some((one) => one.scrollWidth > one.clientWidth));
  expect(wide).toBe(false);
});
