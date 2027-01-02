// @ts-check
/**
 * What the cases ask of the knowledge base as people: a note written as a whole, its text, and a version erased.
 */

import { REQUEST_TIMEOUT_MS, isRecord, send, idUnder } from './api-request.js';

/** The settings of a server whose projects may keep their documents. */
export const KEEPS_NOTES = Object.freeze({ YW_TRIAL_KNOWLEDGE: '1' });

/**
 * Turns the knowledge base of the project on.
 * @param {string} baseUrl
 * @param {string} token an admin's bearer token
 */
export async function keepNotes(baseUrl, token) {
  await send(baseUrl, token, 'PUT', '/v1/admin/settings', { knowledge: { enabled: true } }, 200);
}

/**
 * Writes a whole note: a new one, or the one whose version `from` it was made of.
 * @param {string} baseUrl
 * @param {string} token
 * @param {string} path
 * @param {string} text
 * @param {number | null} [from]
 * @returns {Promise<{ document: number, version: number }>}
 */
export async function writeNote(baseUrl, token, path, text, from = null) {
  const query = new URLSearchParams({ path, key: crypto.randomUUID(), ...(from === null ? {} : { from: String(from) }) });
  const response = await fetch(`${baseUrl}/v1/knowledge/document?${query}`, {
    method: 'PUT',
    headers: { authorization: `Bearer ${token}`, 'content-type': 'text/plain' },
    body: text,
    signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
  });
  const body = await response.json();
  if (!response.ok || !isRecord(body) || typeof body.version !== 'number') {
    throw new Error(`the note was not written: ${response.status} ${JSON.stringify(body)}`);
  }
  return { document: idUnder(body, 'document'), version: body.version };
}

/**
 * The text of a note as the server has it, and the version that it is.
 * @param {string} baseUrl
 * @param {string} token
 * @param {string} path
 * @returns {Promise<{ text: string, version: number }>}
 */
export async function readNote(baseUrl, token, path) {
  const response = await fetch(`${baseUrl}/v1/knowledge/document/content?${new URLSearchParams({ path })}`, {
    headers: { authorization: `Bearer ${token}` },
    signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
  });
  if (!response.ok) {
    throw new Error(`the note was not read: ${response.status}`);
  }
  return { text: await response.text(), version: Number(response.headers.get('yw-version')) };
}

/**
 * Erases the text of versions of a note.
 * @param {string} baseUrl
 * @param {string} token an admin's bearer token
 * @param {string} path
 * @param {number[]} versions
 */
export async function eraseVersions(baseUrl, token, path, versions) {
  await send(baseUrl, token, 'POST', '/v1/knowledge/document/erase', { path, versions }, 200);
}
