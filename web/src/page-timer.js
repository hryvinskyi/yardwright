// @ts-check
/** The timer of the page, for the modules that are given one. */

/** @type {import('./coalesce.js').Timer<ReturnType<typeof setTimeout>>} */
export const PAGE_TIMER = Object.freeze({
  set: (run, ms) => setTimeout(run, ms),
  clear: (handle) => clearTimeout(handle),
});
