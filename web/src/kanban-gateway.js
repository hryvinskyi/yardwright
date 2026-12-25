// @ts-check
/**
 * The board's door to the server: reads the board and an item's window, and sends the changes a
 * person asks for, each under the token of the page's form. What an answer means is told as one of
 * a few outcomes, so nothing past this module knows a status or a header.
 *
 * A read that fails can be made again. A change that got no answer cannot be told from one that was
 * made, so it is never sent again here: the outcome is `unknown`, and the person looks first.
 */

import { ContractError, isRecord } from './shape.js';
import { parseBoard } from './kanban-cards.js';
import { parseControl } from './kanban-control.js';
import { parseItem } from './kanban-item.js';
import { parseSteps } from './kanban-steps.js';

/** How long an answer may take, in milliseconds: longer than the server lets a request run. */
const TIMEOUT_MS = 12_000;

/** The header a change carries the token of the page's form in. */
const TOKEN_HEADER = 'x-form-token';

/**
 * What a read came to. `missing`: the address names nothing that the viewer may see.
 * @template T
 * @typedef {{ kind: 'ok', value: T } | { kind: 'missing' } | { kind: 'signed-out' } | { kind: 'failed' }} ReadOutcome
 */

/**
 * What a change came to: made, with the answer's body; refused for a reason the server words;
 * `signed-out`, because the session ended; or `unknown`, because no answer came.
 * @typedef {{ kind: 'ok', body: unknown }
 *   | { kind: 'refused', code: string, message: string, details: Readonly<Record<string, unknown>> }
 *   | { kind: 'signed-out' }
 *   | { kind: 'unknown' }} ChangeOutcome
 */

/**
 * A change of the project: the request's method, its path under the board's API and its body.
 * @typedef {{ method: 'POST' | 'PUT' | 'PATCH' | 'DELETE', path: string, body?: Readonly<Record<string, unknown>> }} Change
 */

/**
 * @typedef {object} KanbanGateway
 * @property {(signal: AbortSignal) => Promise<ReadOutcome<import('./kanban-cards.js').Board>>} board
 * @property {(id: number, signal: AbortSignal) => Promise<ReadOutcome<import('./kanban-item.js').Item>>} item
 * @property {(whose: import('./kanban-filter.js').Session, side: import('./kanban-feed.js').Side, signal: AbortSignal)
 *   => Promise<ReadOutcome<import('./kanban-steps.js').StepPage>>} steps
 * @property {(signal: AbortSignal) => Promise<ReadOutcome<import('./kanban-control.js').Control>>} control the
 *   viewer's machines, and what was asked of them
 * @property {(change: Change) => Promise<ChangeOutcome>} send
 */

/**
 * What the door is opened with.
 * @typedef {object} GatewayOptions
 * @property {string} base the path every address of the board's API starts with
 * @property {string} token the token of the page's form
 * @property {typeof fetch} [fetchImpl]
 * @property {number} [timeoutMs]
 */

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
 * @param {GatewayOptions} options
 * @returns {KanbanGateway}
 */
export function kanbanGateway({ base, token, fetchImpl = fetch, timeoutMs = TIMEOUT_MS }) {
  /**
   * @template T
   * @param {string} path
   * @param {(body: unknown) => T} parse
   * @param {AbortSignal} signal
   * @returns {Promise<ReadOutcome<T>>}
   */
  const read = async (path, parse, signal) => {
    try {
      const response = await fetchImpl(`${base}${path}`, {
        credentials: 'same-origin',
        cache: 'no-store',
        headers: { Accept: 'application/json' },
        signal: AbortSignal.any([signal, AbortSignal.timeout(timeoutMs)]),
      });
      if (response.status === 401) {
        return { kind: 'signed-out' };
      }
      if (response.status === 404) {
        return { kind: 'missing' };
      }
      return response.ok ? { kind: 'ok', value: parse(await response.json()) } : { kind: 'failed' };
    } catch (error) {
      signal.throwIfAborted();
      if (error instanceof ContractError) {
        console.error('yw: the server answered the board in a shape this page does not know', path, error);
      }
      return { kind: 'failed' };
    }
  };

  return {
    board: (signal) => read('/kanban', parseBoard, signal),
    item: (id, signal) => read(`/kanban/items/${id}`, parseItem, signal),
    steps: ({ run, helper }, side, signal) => {
      const asked = { ...side, ...(helper === null ? {} : { agent: helper }) };
      const query = new URLSearchParams(Object.entries(asked).map(([name, value]) => [name, String(value)]));
      return read(`/runs/${encodeURIComponent(run)}/steps?${query}`, parseSteps, signal);
    },
    control: (signal) => read('/run-control', parseControl, signal),
    send: async ({ method, path, body }) => {
      try {
        const response = await fetchImpl(`${base}${path}`, {
          method,
          credentials: 'same-origin',
          headers: { Accept: 'application/json', 'Content-Type': 'application/json', [TOKEN_HEADER]: token },
          body: body === undefined ? null : JSON.stringify(body),
          signal: AbortSignal.timeout(timeoutMs),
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
    },
  };
}
