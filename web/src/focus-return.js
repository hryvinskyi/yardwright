// @ts-check
/**
 * Where the focus goes back to once a region it was inside has been replaced: the element of the
 * new region that stands for the one that had it. Pure, so a test reaches it without a page.
 */

/**
 * What an element is recognised by: its id, its `href`, whether it is the heading of its region, which
 * has one at most, the lines it shows when it is a block of code, and what it does when it is a control
 * without an id of its own.
 * @typedef {{ id: string, href: string, heading: boolean, code: string, control: string }} Identity
 */

/**
 * The candidate with the id of the element that had the focus, or else the one with its `href`, or
 * else the heading for a heading, or else the block of the same code, or else the control that does the
 * same; -1 when none has. An empty id, `href`, code or control matches nothing.
 * @param {Identity} was
 * @param {readonly Identity[]} candidates
 * @returns {number}
 */
export function focusIndex(was, candidates) {
  /** @type {readonly ((candidate: Identity) => boolean)[]} */
  const matches = [
    ({ id }) => id !== '' && id === was.id,
    ({ href }) => href !== '' && href === was.href,
    ({ heading }) => heading && was.heading,
    ({ code }) => code !== '' && code === was.code,
    ({ control }) => control !== '' && control === was.control,
  ];
  return matches.map((match) => candidates.findIndex(match)).find((index) => index !== -1) ?? -1;
}
