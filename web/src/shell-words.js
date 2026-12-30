// @ts-check
/** Names in the commands that a person copies into a terminal. Pure. */

/**
 * A name as one word of a shell, which reads nothing in it: git lets a branch be called `$(id)` or `a;b`, and
 * whoever pushes one chooses that name.
 * @param {string} name
 */
export const quoted = (name) => `'${name.replaceAll("'", "'\\''")}'`;
