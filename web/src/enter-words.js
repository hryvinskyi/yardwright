// @ts-check
/**
 * Why nobody signs in with a link, and what the person does next: apart for a link that a terminal made and
 * for one that came by mail. Pure, so a test reads the words without a page.
 */

import { oneOf } from './shape.js';
import { tr } from './translate.js';

/** Where a link came from. @typedef {'terminal' | 'mail'} Source */

/** @type {import('./shape.js').Parse<Source>} */
export const source = oneOf(/** @type {const} */ (['terminal', 'mail']));

/**
 * Why nobody signs in from the page. `warning`: what else the person should know; `mayBeIn`: they may be
 * signed in with this very link.
 * @typedef {{ why: string, warning: string | null, mayBeIn: boolean }} End
 */

/** What a source says of a link that signs nobody in. @typedef {{ again: End, gone: End, cookieLost: End }} Ends */

const KEEPS_NO_COOKIE = tr('This browser kept no cookie of this page, so nobody can sign in here. Older versions of Safari keep none from an address that begins with http://.');

/**
 * `again`: the page has no ticket or is too old; `gone`: the ticket signs nobody in; `cookieLost`: the page,
 * just opened, is not known to the server. Over plain http some browsers keep no cookie marked for https
 * alone, as the page's is.
 * @type {Readonly<Record<Source, Ends>>}
 */
const ENDS = Object.freeze({
  terminal: {
    again: { why: tr('This page alone signs nobody in, as after it was loaded again.'), warning: null, mayBeIn: false },
    gone: {
      why: tr('This link signs nobody in any more. It works once and for one minute, and a newer one ends it.'),
      warning: tr('If you did not open it before, somebody else may have. Then have an admin of your project make a new token for you.'),
      mayBeIn: false,
    },
    cookieLost: {
      why: KEEPS_NO_COOKIE,
      warning: tr('Open it in another browser: yw open --print shows a link at a terminal.'),
      mayBeIn: false,
    },
  },
  mail: {
    again: {
      why: tr('This page alone signs nobody in, as after it was loaded again. Open the link in the mail once more.'),
      warning: null,
      mayBeIn: false,
    },
    gone: {
      why: tr('This link signs nobody in any more. It works once and for 15 minutes, and signing in with another one ends it. Ask for a new one where you sign in.'),
      warning: tr('If you did not use it, somebody else who reads your mail may have. Then have an admin of your project make a new token for you: that signs you out of every browser.'),
      mayBeIn: false,
    },
    cookieLost: { why: KEEPS_NO_COOKIE, warning: tr('Open the link in the mail in another browser.'), mayBeIn: false },
  },
});

/** What a ticket that is used up means to somebody who may have used it themself. @type {End} */
const GONE_AFTER_LOST = Object.freeze({
  why: tr('This link is used up, so you may be signed in already. Open the page to see.'), warning: null, mayBeIn: true,
});

/** What it means that the page has no ticket. @param {Source} by @returns {End} */
export const withoutTicket = (by) => ENDS[by].again;

/**
 * What a refusal means for whoever wants to sign in; `null` when the page can go on after it.
 * @param {Source} by
 * @param {string} code
 * @param {{ isJustOpened: boolean, isPlain: boolean, isUnsure: boolean }} page `isPlain`: it came over plain http;
 *   `isUnsure`: a request to sign in got no answer, so the browser may be signed in
 * @returns {End | null}
 */
export const endOf = (by, code, { isJustOpened, isPlain, isUnsure }) => {
  switch (code) {
    case 'ticket_gone':
      return isUnsure ? GONE_AFTER_LOST : ENDS[by].gone;
    case 'form_expired':
      return isJustOpened && isPlain ? ENDS[by].cookieLost : ENDS[by].again;
    default:
      return null;
  }
};
