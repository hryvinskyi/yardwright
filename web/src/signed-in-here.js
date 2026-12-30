// @ts-check
/** Who is signed in in this browser, as the server names them to a page that lets somebody in. */

import { id, record, text } from './shape.js';

/** `member` is the id by which the tab keeps what they typed. @typedef {{ member: string, handle: string, project: string }} SignedIn */

/** @type {import('./shape.js').Parse<SignedIn>} */
export const signedIn = (value, path) => {
  const who = record(value, path);
  return {
    member: String(id(who.member, `${path}.member`)),
    handle: text(who.handle, `${path}.handle`),
    project: text(who.project, `${path}.project`),
  };
};

/** Whom the person agrees to sign out here, as a request names them. @param {SignedIn | null} who */
export const namedOf = (who) => (who === null ? null : { handle: who.handle, project: who.project });
