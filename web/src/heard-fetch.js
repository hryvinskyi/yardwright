// @ts-check
/**
 * Telling a page of every answer it got from its server, and of every request that got none. A proxy in
 * front of the server answers in its place while the server is away, and that is no answer.
 */

/** What a proxy says when it reaches no server behind it; the server itself uses some of them too. */
const OF_PROXIES = new Set([502, 503, 504]);

/**
 * Whether an answer is the server's own. It words its refusals in JSON, which no proxy in front of it does.
 * @param {Pick<Response, 'status' | 'headers'>} response
 */
export const isFromServer = ({ status, headers }) =>
  !OF_PROXIES.has(status) || (headers.get('content-type') ?? '').startsWith('application/json');

/** Whether a request ended because the page wanted its answer no more. @param {unknown} error */
const isGivenUp = (error) => error instanceof DOMException && error.name === 'AbortError';

/**
 * `ask`, with what came of each request told.
 * @param {typeof fetch} ask
 * @param {{ heard: () => void, unanswered: () => void }} link
 * @returns {typeof fetch}
 */
export const heardFetch = (ask, { heard, unanswered }) => async (input, init) => {
  /** @type {Response} */
  let response;
  try {
    response = await ask(input, init);
  } catch (error) {
    if (!isGivenUp(error)) {
      unanswered();
    }
    throw error;
  }
  if (isFromServer(response)) {
    heard();
  } else {
    unanswered();
  }
  return response;
};
