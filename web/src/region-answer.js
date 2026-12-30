// @ts-check
/**
 * The named regions (`[data-region]`) of an answer: fetching a page of this service, judging what
 * answered, and reading the regions out of it. An answer is read only when it is the page of a live
 * session, and names the member whom the page shown was drawn for: a sign-in page, an error page, a
 * proxy's answer or the page of somebody who signed in with the same browser since never reaches the page.
 */

import { isFromServer } from './heard-fetch.js';

/** How long a page may take to answer, in milliseconds, when the caller does not say. */
const DEFAULT_TIMEOUT_MS = 5000;

/**
 * A node of a parsed answer, as far as the regions are read from it.
 * @typedef {{ getAttribute(name: string): string | null }} RegionNode
 */

/**
 * A parsed answer, as far as the regions and the title of its page are read from it.
 * @template {RegionNode} E
 * @typedef {{ title: string, querySelectorAll(selectors: string): ArrayLike<E> }} ParsedAnswer
 */

/**
 * The regions of an answer by name, with the title of its page; the session ended; the answer cannot be
 * shown; or the server gave none.
 * @template {RegionNode} E
 * @typedef {{ kind: 'ok', regions: Map<string, E>, title: string } | { kind: 'signed-out' } | { kind: 'failed' } | { kind: 'unanswered' }} RegionsAnswerOf
 */

/** @typedef {RegionsAnswerOf<Element>} RegionsAnswer */

/**
 * What fetching regions needs besides the address and the names.
 * @typedef {object} RequestOptions
 * @property {AbortSignal} [signal] the caller's: aborting it rejects with its reason
 * @property {number} [timeoutMs] the deadline, 5000 when absent
 * @property {string} [loginPath] the sign-in page's path: a redirect that lands there means the
 *   session ended
 * @property {string} [member] whom the page shown was drawn for: an answer drawn for another means the
 *   session ended, and one that names nobody cannot be shown
 * @property {typeof fetch} [fetchImpl]
 */

/**
 * Fetching the regions of a page, as the screens' scripts are given it.
 * @typedef {(url: string, names: readonly string[], options?: { signal?: AbortSignal }) => Promise<RegionsAnswer>}
 *   FetchRegions
 */

/**
 * `read` the answer's regions; `signed-out`, because the session ended; `failed` for an answer
 * that is not a page of this service.
 * @typedef {'read' | 'signed-out' | 'failed'} AnswerVerdict
 */

/**
 * Whether a `Content-Type` header names HTML.
 * @param {string} contentType
 * @returns {boolean}
 */
function isHtml(contentType) {
  const [type = ''] = contentType.split(';');
  return type.trim().toLowerCase() === 'text/html';
}

/**
 * The path of an absolute address; `null` when it is not one.
 * @param {string} address
 * @returns {string | null}
 */
function pathOf(address) {
  try {
    return new URL(address).pathname;
  } catch {
    return null;
  }
}

/**
 * The verdict on an answer before its body is read: a `401`, or a redirect that lands on the
 * sign-in page, means the session ended; a `200` or a `404` in HTML is a page whose regions may be
 * read; anything else fails.
 * @param {{ status: number, redirected: boolean, finalPath: string | null, contentType: string }} answer
 * @param {string | undefined} loginPath
 * @returns {AnswerVerdict}
 */
export function answerVerdict({ status, redirected, finalPath, contentType }, loginPath) {
  if (status === 401) {
    return 'signed-out';
  }
  if (redirected && loginPath !== undefined && finalPath === loginPath) {
    return 'signed-out';
  }
  return (status === 200 || status === 404) && isHtml(contentType) ? 'read' : 'failed';
}

/**
 * The regions of a parsed answer by name, the first of each name; `null` when one is missing.
 * @template {RegionNode} E
 * @param {ParsedAnswer<E>} parsed
 * @param {readonly string[]} names
 * @returns {Map<string, E> | null}
 */
function pickRegions(parsed, names) {
  /** @type {Map<string, E>} */
  const found = new Map();
  for (const node of Array.from(parsed.querySelectorAll('[data-region]'))) {
    const name = node.getAttribute('data-region');
    if (name !== null && names.includes(name) && !found.has(name)) {
      found.set(name, node);
    }
  }
  return names.every((name) => found.has(name)) ? found : null;
}

/**
 * Whom a parsed answer says it was drawn for; `null` when it names nobody.
 * @param {Pick<ParsedAnswer<RegionNode>, 'querySelectorAll'>} parsed
 * @returns {string | null}
 */
function memberOf(parsed) {
  const [named] = Array.from(parsed.querySelectorAll('[data-member]'));
  return named?.getAttribute('data-member') ?? null;
}

/**
 * Fetches a page of this service and returns the named regions of the answer, parsed by `parse`.
 * @template {RegionNode} E
 * @param {string} url same-origin address
 * @param {readonly string[]} names the data-region names wanted
 * @param {(html: string) => ParsedAnswer<E>} parse
 * @param {RequestOptions} [options]
 * @returns {Promise<RegionsAnswerOf<E>>}
 */
export async function requestRegions(url, names, parse, options = {}) {
  const { signal: caller, timeoutMs = DEFAULT_TIMEOUT_MS, loginPath, member, fetchImpl = fetch } = options;
  const deadline = AbortSignal.timeout(timeoutMs);
  try {
    const response = await fetchImpl(url, {
      method: 'GET',
      credentials: 'same-origin',
      redirect: 'follow',
      cache: 'no-store',
      headers: { Accept: 'text/html' },
      signal: caller === undefined ? deadline : AbortSignal.any([caller, deadline]),
    });
    if (!isFromServer(response)) {
      caller?.throwIfAborted();
      return { kind: 'unanswered' };
    }
    const verdict = answerVerdict(
      {
        status: response.status,
        redirected: response.redirected,
        finalPath: pathOf(response.url),
        contentType: response.headers.get('Content-Type') ?? '',
      },
      loginPath,
    );
    if (verdict !== 'read') {
      caller?.throwIfAborted();
      return { kind: verdict };
    }
    const html = await response.text();
    caller?.throwIfAborted();
    const parsed = parse(html);
    const drawnFor = memberOf(parsed);
    if (member !== undefined && drawnFor !== null && drawnFor !== member) {
      return { kind: 'signed-out' };
    }
    const regions = pickRegions(parsed, names);
    if (regions === null || (member !== undefined && drawnFor === null)) {
      console.error('yw: a page answered without a region it was asked for, or without its member', url);
      return { kind: 'failed' };
    }
    return { kind: 'ok', regions, title: parsed.title };
  } catch (error) {
    if (caller?.aborted) {
      throw error;
    }
    console.error('yw: a page could not be read', url, error);
    return { kind: 'unanswered' };
  }
}

/**
 * Parses an answer's text as an HTML document, inert: its scripts never run.
 * @param {string} html
 * @returns {Document}
 */
function parseHtml(html) {
  return new DOMParser().parseFromString(html, 'text/html');
}

/**
 * Fetches a page of this service and returns the named regions of the answer.
 * @param {string} url same-origin address
 * @param {readonly string[]} names the data-region names wanted
 * @param {RequestOptions & { parse?: (html: string) => Document }} [options]
 * @returns {Promise<RegionsAnswer>}
 */
export function fetchRegions(url, names, options = {}) {
  /** @type {(html: string) => ParsedAnswer<Element>} */
  const parse = options.parse ?? parseHtml;
  return requestRegions(url, names, parse, options);
}
