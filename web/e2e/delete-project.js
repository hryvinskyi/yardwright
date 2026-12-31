// @ts-check
/** Having a project deleted from a page of its admin. */

import { expect } from './fixtures.js';

/**
 * Deletes the project as the page of an admin does, since no token may ask for it.
 * @param {import('@playwright/test').Page} page a page of the admin
 * @param {string} slug the project's
 * @returns {Promise<void>}
 */
export async function deleteProject(page, slug) {
  const status = await page.evaluate(async (typed) => {
    const token = document.querySelector('[data-form-token]')?.getAttribute('data-form-token') ?? '';
    const answer = await fetch('/ui/api/project/end', {
      method: 'POST',
      headers: { 'content-type': 'application/json', 'x-form-token': token },
      body: JSON.stringify({ slug: typed }),
    });
    return answer.status;
  }, slug);
  expect(status).toBe(200);
}
