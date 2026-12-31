// @ts-check
/** The link of an invitation. */

/** The page that joins. */
const PAGE = '/ui/join';

/** @param {string} origin the address of the server @param {string} secret */
export const linkOf = (origin, secret) => `${origin}${PAGE}#${secret}`;
