// @ts-check
/** The mail address of the person and how it stands, as the server says it. */

import { flag, instant, nullable, oneOf, record, text } from './shape.js';

/**
 * How an address stands. `pending`: it waits for the code sent there; `broken`: mail did not reach it.
 * @typedef {'none' | 'pending' | 'confirmed' | 'broken'} Standing
 */

/**
 * @typedef {object} MailAddress
 * @property {boolean} offered whether a link sent by mail signs anybody in on this server
 * @property {Standing} state
 * @property {string} address `''` where there is none
 * @property {Date | null} until when the code sent there is of no use any more; `null` where none is awaited
 * @property {boolean} signsIn whether a link sent there signs the person in
 * @property {boolean} mayChange whether they signed in so lately that they may set an address or let it sign them in
 */

const standing = oneOf(/** @type {const} */ (['none', 'pending', 'confirmed', 'broken']));

/** @param {unknown} body @returns {MailAddress} */
export const parseMail = (body) => {
  const raw = record(body, 'mail');
  return {
    offered: flag(raw.offered, 'mail.offered'),
    state: standing(raw.state, 'mail.state'),
    address: nullable(text)(raw.address, 'mail.address') ?? '',
    until: nullable(instant)(raw.expires_at, 'mail.expires_at'),
    signsIn: flag(raw.signs_in, 'mail.signs_in'),
    mayChange: flag(raw.may_change, 'mail.may_change'),
  };
};
