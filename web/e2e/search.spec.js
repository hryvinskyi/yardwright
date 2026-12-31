// @ts-check
/**
 * The search palette in a real browser: the command key with K and `/` open it, and so does typing
 * in the rail's search box, while tabbing onto that box does not; `Escape` closes it and gives the
 * focus back to where it was, and scrolls nothing; after a refresh of the page meanwhile the focus
 * goes to what stands in that place now, or else to the heading of its region, or else to the rail's
 * search box; a pull request's number finds the pull request first, its outside link leading to its
 * own page, and Enter opens its claim; a word of a claim's title finds the claim; a search that fails
 * for a new query leaves no hit of the earlier one to open and says it failed until the next answer.
 */

import { expect, test } from './fixtures.js';
import { expectReplaced, markElement } from './same-document.js';
import { SHARED_FILE, TITLES, seedWidgets } from './seed.js';
import { signIn } from './sign-in.js';
import { claimFrom, releaseItem } from './yw-api.js';

/**
 * The palette's dialog.
 * @param {import('@playwright/test').Page} page
 * @returns {import('@playwright/test').Locator}
 */
function palette(page) {
  return page.locator('dialog[data-palette]');
}

/**
 * The rail's search box.
 * @param {import('@playwright/test').Page} page
 * @returns {import('@playwright/test').Locator}
 */
function railSearch(page) {
  return page.locator('#rail form[data-search]').getByRole('searchbox', { name: 'Search everything' });
}

/**
 * Presses Tab, from the element focused, until `target` has the focus.
 * @param {import('@playwright/test').Page} page
 * @param {import('@playwright/test').Locator} target
 * @returns {Promise<void>}
 */
async function tabTo(page, target) {
  for (let presses = 0; presses < 5; presses += 1) {
    await page.keyboard.press('Tab');
    if (await target.evaluate((element) => element === document.activeElement)) {
      return;
    }
  }
  throw new Error('Tab did not reach the element');
}

test('the command key with K and / open the palette, and Escape gives the focus back', async ({ page, yw }) => {
  await seedWidgets(yw);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/claims`);
  const heading = page.getByRole('heading', { level: 1 });

  await heading.focus();
  await page.keyboard.press('ControlOrMeta+k');
  await expect(palette(page)).toBeVisible();
  await expect(page.locator('input[data-palette-input]')).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(palette(page)).toBeHidden();
  await expect(heading).toBeFocused();

  await page.keyboard.press('/');
  await expect(palette(page)).toBeVisible();
  await expect(page.locator('input[data-palette-input]')).toHaveValue('');
  await page.keyboard.press('Escape');
  await expect(palette(page)).toBeHidden();
  await expect(heading).toBeFocused();
});

test('a palette closed after the page under it was refreshed gives the focus to what stands where it was', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/claims`);
  const link = page.locator('[data-region="list"]').getByRole('link', { name: TITLES.review });

  await link.focus();
  await page.keyboard.press('ControlOrMeta+k');
  await expect(palette(page)).toBeVisible();
  await markElement(link);
  await claimFrom(yw.url, yw.memberToken, seeded.queued, 'bob-laptop');
  await expectReplaced(link);
  await page.keyboard.press('Escape');
  await expect(palette(page)).toBeHidden();
  await expect(link).toBeFocused();
});

test('a palette closed when nothing stands where the focus was gives it to the heading there, and scrolls nothing', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await signIn(page, yw.url, yw.adminToken);
  await page.setViewportSize({ width: 1280, height: 320 });
  await page.goto(`${yw.url}/ui/claims/${seeded.review}`);
  const inspector = page.locator('[data-region="inspector"]');
  const scrolled = () => inspector.evaluate((element) => element.scrollTop);

  const overlap = inspector.getByRole('link', { name: SHARED_FILE });
  await overlap.focus();
  await inspector.evaluate((element) => element.scrollTo(0, 80));
  await expect.poll(scrolled).toBe(80);
  await page.keyboard.press('ControlOrMeta+k');
  await expect(palette(page)).toBeVisible();
  await markElement(inspector);
  await releaseItem(yw.url, yw.adminToken, seeded.working);
  await expectReplaced(inspector);
  await expect(overlap).toHaveCount(0);
  await page.keyboard.press('Escape');
  await expect(palette(page)).toBeHidden();
  await expect(inspector.locator('[data-inspector-heading]')).toBeFocused();
  expect(await scrolled()).toBe(80);
});

test("a palette closed when nothing in the rail stands where the focus was gives it to the rail's search box", async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/claims`);
  const rail = page.locator('#rail');

  await rail.getByRole('button', { name: 'Sign out' }).focus();
  await page.keyboard.press('ControlOrMeta+k');
  await expect(palette(page)).toBeVisible();
  await markElement(rail);
  await claimFrom(yw.url, yw.memberToken, seeded.queued, 'bob-laptop');
  await expectReplaced(rail);
  await page.keyboard.press('Escape');
  await expect(palette(page)).toBeHidden();
  await expect(railSearch(page)).toBeFocused();
});

test('a palette opened and closed again before its first closing is handled gives the focus back to where it was', async ({ page, yw }) => {
  const seeded = await seedWidgets(yw);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/claims`);
  const heading = page.getByRole('heading', { level: 1 });
  await heading.focus();
  await page.keyboard.press('ControlOrMeta+k');
  await expect(palette(page)).toBeVisible();

  // The browser gives the focus back by itself to an element that is still there, so the page is
  // refreshed first.
  await markElement(heading);
  await claimFrom(yw.url, yw.memberToken, seeded.queued, 'bob-laptop');
  await expectReplaced(heading);

  // The keys reach the page in one task, as keys queued behind a busy page do, so both closings are
  // handled only after the last of them.
  await palette(page).evaluate((dialog) => new Promise((resolve) => {
    let handled = 0;
    dialog.addEventListener('close', () => {
      handled += 1;
      if (handled === 2) {
        resolve(undefined);
      }
    });
    for (const key of ['Escape', '/', 'Escape']) {
      document.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
    }
  }));
  await expect(heading).toBeFocused();
});

test("typing in the rail's search box opens the palette, tabbing onto it does not, and a title's word finds its claim", async ({
  page,
  yw,
}) => {
  await seedWidgets(yw);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/claims`);

  await page.locator('#rail .brand').getByRole('link', { name: 'Yardwright' }).focus();
  await tabTo(page, railSearch(page));
  await expect(palette(page)).toBeHidden();

  await page.keyboard.type('refund');
  await expect(palette(page)).toBeVisible();
  const input = page.locator('input[data-palette-input]');
  await expect(input).toBeFocused();
  await expect(input).toHaveValue('refund');
  await expect(palette(page).locator('[data-hit]').filter({ hasText: TITLES.review }).first()).toBeVisible();

  await page.keyboard.press('Escape');
  await expect(palette(page)).toBeHidden();
  await expect(railSearch(page)).toBeFocused();
  await expect(railSearch(page)).toHaveValue('');
});

test('a palette opened again before its closing is handled keeps what is typed in it', async ({ page, yw }) => {
  await seedWidgets(yw);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/claims`);
  await page.keyboard.press('ControlOrMeta+k');
  await expect(palette(page)).toBeVisible();

  // Escape, `/` and the typing reach the page in one task, as keys queued behind a busy page do, so
  // the palette's closing is handled only once it is open again.
  await page.evaluate(() => {
    /** @param {string} key */
    const press = (key) =>
      document.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
    press('Escape');
    press('/');
    const field = document.querySelector('input[data-palette-input]');
    if (!(field instanceof HTMLInputElement)) {
      throw new Error('the palette has no input');
    }
    field.value = 'refund';
    field.dispatchEvent(new Event('input', { bubbles: true }));
  });

  const input = page.locator('input[data-palette-input]');
  await expect(palette(page)).toBeVisible();
  await expect(input).toHaveValue('refund');
  await expect(input).toBeFocused();
  await expect(palette(page).locator('[data-hit]').filter({ hasText: TITLES.review }).first()).toBeVisible();
});

test("a pull request's number finds it first, its outside link leads to its own page, and Enter opens its claim", async ({
  page,
  yw,
}) => {
  const seeded = await seedWidgets(yw);
  await signIn(page, yw.url, yw.adminToken);

  await page.keyboard.press('ControlOrMeta+k');
  await page.locator('input[data-palette-input]').fill('12');
  const first = palette(page).locator('[data-hit]').first();
  await expect(first).toContainText('acme/widgets#12');
  await expect(first).toHaveAttribute('aria-selected', 'true');
  await expect(palette(page).locator('[data-hit][aria-selected="true"] a[data-hit-out]')).toHaveAttribute(
    'href',
    'https://github.com/acme/widgets/pull/12',
  );

  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(`${yw.url}/ui/claims/${seeded.review}`);
  await expect(page.locator('[data-region="inspector"] [data-inspector-heading]')).toHaveText(TITLES.review);
});

test('a search that fails for a new query leaves no hit of the earlier query, and offers its page beside the commands', async ({ page, yw }) => {
  await seedWidgets(yw);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/claims`);
  await page.route(/\/ui\/search\?.*palette=1/, async (route) => {
    const query = new URL(route.request().url()).searchParams.get('q');
    if (query === 'refund' || query === 'new') {
      await route.fulfill({ status: 503, contentType: 'text/plain', body: 'unavailable' });
    } else {
      await route.continue();
    }
  });

  await page.keyboard.press('ControlOrMeta+k');
  const input = page.locator('input[data-palette-input]');
  await input.fill('billing');
  const hits = palette(page).locator('[data-hit]');
  await expect(hits.first()).toBeVisible();
  await expect(hits.first()).toHaveAttribute('aria-selected', 'true');

  const failed = page.waitForResponse((response) => response.status() === 503);
  await input.fill('refund');
  await failed;
  await expect(hits).toHaveText(['Search on its page']);
  await expect(hits).toHaveAttribute('aria-selected', 'true');
  await expect(palette(page).getByRole('status')).toHaveText('The search did not answer.');
  await expect(palette(page).locator('.pal__hint')).toHaveCount(1);

  await input.fill('new');
  await expect(hits.first()).toContainText('New item');
  await expect(hits.last()).toHaveText('Search on its page');
  await input.fill('refund');
  await expect(hits).toHaveCount(1);
  await expect(hits.locator('a')).toHaveAttribute('href', '/ui/search?q=refund');
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(`${yw.url}/ui/search?q=refund`);
});

test('the line saying a search failed gives way to the hits of the next search that answers', async ({
  page,
  yw,
}) => {
  await seedWidgets(yw);
  await signIn(page, yw.url, yw.adminToken);
  await page.goto(`${yw.url}/ui/claims`);
  await page.route(/\/ui\/search\?.*palette=1/, async (route) => {
    if (new URL(route.request().url()).searchParams.get('q') === 'refund') {
      await route.fulfill({ status: 503, contentType: 'text/plain', body: 'unavailable' });
    } else {
      await route.continue();
    }
  });

  await page.keyboard.press('ControlOrMeta+k');
  const input = page.locator('input[data-palette-input]');
  const failure = palette(page).locator('[data-palette-failed]');
  await input.fill('refund');
  await expect(failure).toBeVisible();

  await input.fill('billing');
  await expect(palette(page).locator('[data-hit]').first()).toBeVisible();
  await expect(failure).toHaveCount(0);

  await input.fill('');
  await expect(failure).toHaveCount(0);
  await expect(palette(page).locator('.pal__hint')).toBeVisible();
});
