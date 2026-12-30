// @ts-check
/**
 * The link of an invitation. Its secret stands behind the `#` of the address, which a browser sends to no
 * server.
 */

/** The page that joins. */
const PAGE = '/ui/join';

/** @param {string} origin the address of the server @param {string} secret */
export const linkOf = (origin, secret) => `${origin}${PAGE}#${secret}`;

/** The secret behind the `#` of an address; `null` where none stands there. @param {string} hash */
export const secretIn = (hash) => /^#(yw_[\w-]+)$/.exec(hash)?.[1] ?? null;
