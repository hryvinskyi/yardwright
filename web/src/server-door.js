// @ts-check
/**
 * The door the scripts of a page go to the server through: what they read there, and the changes a person
 * asks for, each under the token of the page's form. What an answer means is told as one of a few
 * outcomes, so nothing past this module knows a status or a header.
 *
 * Whoever signs in in another tab is who the server answers from then on. What a page shows and keeps is
 * of the member it was drawn for, so every read behind the door names them, and to the page of anybody
 * else the session is over. A file has an address of its own, outside the door: the server answers it to
 * whoever is signed in, as it does when a link to it is followed.
 *
 * A read that fails can be made again. A change that got no answer cannot be told from one that was
 * made, so it is never sent again here: the outcome is `unknown`, and the person looks first. While the
 * server does not answer at all no change goes to it, and that is refused here: nothing was made.
 */

import { ContractError, isRecord } from './shape.js';
import { tr } from './translate.js';

/** How long an answer may take, in milliseconds: longer than the server lets a request run. */
const TIMEOUT_MS = 12_000;

/** The header a change carries the token of the page's form in. */
const TOKEN_HEADER = 'x-form-token';

/** The header a read names the member of the page in. */
const MEMBER_HEADER = 'x-page-member';

/**
 * What a read came to. `missing`: the address names nothing that the viewer may see.
 * @template T
 * @typedef {{ kind: 'ok', value: T } | { kind: 'missing' } | { kind: 'signed-out' } | { kind: 'failed' }} ReadOutcome
 */

/**
 * What a change came to: made, with the answer's body; refused for a reason in words, so nothing was made;
 * `signed-out`, because the session ended; or `unknown`, because no answer came.
 * @typedef {{ kind: 'ok', body: unknown }
 *   | { kind: 'refused', code: string, message: string, details: Readonly<Record<string, unknown>> }
 *   | { kind: 'signed-out' }
 *   | { kind: 'unknown' }} ChangeOutcome
 */

/**
 * A change: the request's method, its path behind the door and its body.
 * @typedef {{ method: 'POST' | 'PUT' | 'PATCH' | 'DELETE', path: string, body?: Readonly<Record<string, unknown>> }} Change
 */

/**
 * What the door is opened with.
 * @typedef {object} DoorOptions
 * @property {string} base the path every address behind the door starts with
 * @property {string} token the token of the page's form
 * @property {string} member the member the page was drawn for
 * @property {typeof fetch} [fetchImpl]
 * @property {() => boolean} [isLost] whether the server is known not to answer
 * @property {number} [timeoutMs]
 */

/**
 * What a request that changes something is made of.
 * @typedef {{ method: Change['method'], type: string, body: BodyInit | null, signal: AbortSignal }} Asked
 */

/** @typedef {ReturnType<typeof openDoor>} Door */

/** What becomes of a change while the server does not answer. */
const UNSENT = Object.freeze({
  kind: /** @type {const} */ ('refused'), code: 'not_sent', message: tr('Nothing was sent: there was no connection.'), details: Object.freeze({}),
});

/** Whether a change did not go to the server at all. @param {ChangeOutcome} outcome */
export const isUnsent = (outcome) => outcome.kind === 'refused' && outcome.code === UNSENT.code;

/** The refusals that come before the server looks at what is asked. */
const BEFORE_THE_WORK = new Set([UNSENT.code, 'form_expired', 'store_busy']);

/**
 * Whether a change was refused before anybody looked at it. Such a refusal says nothing of an earlier sending of
 * the same change whose answer was lost.
 * @param {ChangeOutcome} outcome
 */
export const isUnheard = (outcome) => outcome.kind === 'refused' && BEFORE_THE_WORK.has(outcome.code);

/** The failures after which the change may have been made all the same. */
const UNSETTLED = new Set(['timeout', 'internal']);

/**
 * The refusal an answer that is no success holds. An answer that is not the API's own, such as a
 * proxy's page, and a failure in the middle of the work tell nothing, so the outcome is unknown.
 * @param {unknown} body
 * @returns {ChangeOutcome}
 */
function refusalOf(body) {
  const error = isRecord(body) ? body.error : undefined;
  if (
    !isRecord(error) || typeof error.code !== 'string' || typeof error.message !== 'string' || UNSETTLED.has(error.code)
  ) {
    return { kind: 'unknown' };
  }
  return {
    kind: 'refused',
    code: error.code,
    message: error.message,
    details: isRecord(error.details) ? error.details : {},
  };
}

/**
 * The door of a page that belongs to no member, which only asks for changes.
 * @param {Omit<DoorOptions, 'member'>} options
 */
export function changesDoor({ base, token, fetchImpl = fetch, isLost = () => false, timeoutMs = TIMEOUT_MS }) {
  /**
   * Asks for a change, once.
   * @param {string} path
   * @param {Asked} asked
   * @returns {Promise<ChangeOutcome>}
   */
  const ask = async (path, { method, type, body, signal }) => {
    if (isLost()) {
      return UNSENT;
    }
    try {
      const response = await fetchImpl(`${base}${path}`, {
        method,
        credentials: 'same-origin',
        headers: { Accept: 'application/json', 'Content-Type': type, [TOKEN_HEADER]: token },
        body,
        signal,
      });
      if (response.status === 401) {
        return { kind: 'signed-out' };
      }
      /** @type {unknown} */
      const answer = await response.json();
      return response.ok ? { kind: 'ok', body: answer } : refusalOf(answer);
    } catch {
      return { kind: 'unknown' };
    }
  };

  return {
    ask,

    /** Sends a change. @param {Change} change @returns {Promise<ChangeOutcome>} */
    send: ({ method, path, body }) => ask(path, {
      method,
      type: 'application/json',
      body: body === undefined ? null : JSON.stringify(body),
      signal: AbortSignal.timeout(timeoutMs),
    }),
  };
}

/** @param {DoorOptions} options */
export function openDoor({ base, token, member, fetchImpl = fetch, isLost, timeoutMs = TIMEOUT_MS }) {
  /**
   * @template T
   * @param {string} url
   * @param {string} accept
   * @param {(response: Response) => Promise<T>} take
   * @param {AbortSignal} signal
   * @returns {Promise<ReadOutcome<T>>}
   */
  const get = async (url, accept, take, signal) => {
    try {
      const response = await fetchImpl(url, {
        credentials: 'same-origin',
        cache: 'no-store',
        headers: { Accept: accept, [MEMBER_HEADER]: member },
        signal: AbortSignal.any([signal, AbortSignal.timeout(timeoutMs)]),
      });
      if (response.status === 401) {
        return { kind: 'signed-out' };
      }
      if (response.status === 404) {
        return { kind: 'missing' };
      }
      return response.ok ? { kind: 'ok', value: await take(response) } : { kind: 'failed' };
    } catch (error) {
      signal.throwIfAborted();
      if (error instanceof ContractError) {
        console.error('yw: the server answered in a shape this page does not know', url, error);
      }
      return { kind: 'failed' };
    }
  };

  /**
   * @template T
   * @param {string} path
   * @param {(body: unknown) => T} parse
   * @param {AbortSignal} signal
   * @returns {Promise<ReadOutcome<T>>}
   */
  const read = (path, parse, signal) => get(`${base}${path}`, 'application/json', async (response) => parse(await response.json()), signal);

  return { get, read, ...changesDoor({ base, token, fetchImpl, isLost, timeoutMs }) };
}
