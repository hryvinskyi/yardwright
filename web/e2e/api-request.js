// @ts-check
/**
 * One request to the server's JSON API, and how a few values are read out of its answer. A body of another
 * shape is an error.
 */

/** How long a request may take, in milliseconds. */
export const REQUEST_TIMEOUT_MS = 10_000;

/** What the server answers when it could not do in time what it was asked. */
const TOO_SLOW = 503;

/**
 * @param {unknown} value
 * @returns {value is Record<string, unknown>}
 */
export function isRecord(value) {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/**
 * The positive whole number at `body[key].id`.
 * @param {unknown} body
 * @param {string} key
 * @returns {number}
 */
export function idUnder(body, key) {
  const inner = isRecord(body) ? body[key] : undefined;
  const id = isRecord(inner) ? inner.id : undefined;
  if (typeof id !== 'number' || !Number.isInteger(id) || id <= 0) {
    throw new Error(`the answer holds no ${key} id`);
  }
  return id;
}

/**
 * The positive whole number at `body[key]`.
 * @param {unknown} body
 * @param {string} key
 * @returns {number}
 */
export function idAt(body, key) {
  const id = isRecord(body) ? body[key] : undefined;
  if (typeof id !== 'number' || !Number.isInteger(id) || id <= 0) {
    throw new Error(`the answer holds no ${key}`);
  }
  return id;
}

/**
 * The text at `body[key][field]`.
 * @param {unknown} body
 * @param {string} key
 * @param {string} field
 * @returns {string}
 */
export function textUnder(body, key, field) {
  const inner = isRecord(body) ? body[key] : undefined;
  const text = isRecord(inner) ? inner[field] : undefined;
  if (typeof text !== 'string') {
    throw new Error(`the answer holds no ${field} of the ${key}`);
  }
  return text;
}

/**
 * @param {string} baseUrl
 * @param {string} token a member's bearer token
 * @param {'GET' | 'PATCH' | 'POST' | 'PUT' | 'DELETE'} method
 * @param {string} path
 * @param {unknown} payload `undefined` for a request without a body
 * @param {number} expected the status a success answers
 * @param {string | null} [program] the program that says it sends this
 * @param {boolean} [isRepeatable] whether it is sent once more to a server that was too slow to answer
 * @returns {Promise<unknown>} the parsed body
 */
export async function send(baseUrl, token, method, path, payload, expected, program = null, isRepeatable = false) {
  const response = await fetch(`${baseUrl}${path}`, {
    method,
    headers: { authorization: `Bearer ${token}`, 'content-type': 'application/json', ...(program === null ? {} : { 'user-agent': program }) },
    body: JSON.stringify(payload),
    signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
  });
  if (isRepeatable && response.status === TOO_SLOW) {
    return send(baseUrl, token, method, path, payload, expected, program);
  }
  if (response.status !== expected) {
    throw new Error(`${method} ${path} answered ${response.status}`);
  }
  return response.json();
}

/**
 * @param {string} baseUrl
 * @param {string} token a member's bearer token
 * @param {string} path
 * @param {unknown} payload
 * @returns {Promise<unknown>} the parsed body of a `201`
 */
export function post(baseUrl, token, path, payload) {
  return send(baseUrl, token, 'POST', path, payload, 201);
}
