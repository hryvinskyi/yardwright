// @ts-check
/**
 * The board's door to the server: reads the board, an item's window and the person's saved texts, and
 * sends the changes a person asks for, each under the token of the page's form. What an answer means is
 * told as one of a few outcomes, so nothing past this module knows a status or a header.
 *
 * Whoever signs in in another tab is who the server answers from then on. What a page shows and keeps is
 * of the member it was drawn for, so every read behind the door names them, and to the page of anybody
 * else the session is over. A file has an address of its own, outside the door: the server answers it to
 * whoever is signed in, as it does when a link to it is followed.
 *
 * A read that fails can be made again. A change that got no answer cannot be told from one that was
 * made, so it is never sent again here: the outcome is `unknown`, and the person looks first.
 */

import { ContractError, isRecord } from './shape.js';
import { parseBoard } from './kanban-cards.js';
import { parseChanges } from './kanban-changes.js';
import { parseReviewers } from './kanban-reviewers.js';
import { parseImpact } from './kanban-impact.js';
import { parseControl } from './kanban-control.js';
import { parseItem } from './kanban-item.js';
import { parseLabels } from './kanban-labels.js';
import { parseAnswer } from './kanban-machine-answer.js';
import { parseSteps } from './kanban-steps.js';
import { parseNamed } from './machine-files.js';
import { parseSealedAnswer } from './machine-sealed.js';
import { parseSetupAnswer } from './machine-setup.js';
import { listPath, parseRunList } from './run-list.js';
import { parseTexts } from './saved-texts.js';

/** How long an answer may take, in milliseconds: longer than the server lets a request run. */
const TIMEOUT_MS = 12_000;

/** How long a file may take, in milliseconds: longer than the server lets one take. */
const FILE_TIMEOUT_MS = 130_000;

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
 * @property {(whose: import('./kanban-paths.js').Session, side: import('./kanban-feed.js').Side, signal: AbortSignal)
 *   => Promise<ReadOutcome<import('./kanban-steps.js').StepPage>>} steps
 * @property {(run: string, signal: AbortSignal) => Promise<ReadOutcome<import('./kanban-changes.js').Changes | null>>} changes
 *   what a run changed; `null` when nothing is kept of it
 * @property {(run: string, signal: AbortSignal) => Promise<ReadOutcome<import('./kanban-reviewers.js').Reviewers>>} reviewers
 *   what the reviewers of a run's pull request said at its lines
 * @property {(item: number, revisions: readonly string[], signal: AbortSignal) => Promise<ReadOutcome<import('./kanban-impact.js').Impact>>} impact
 *   what the branches of an item affect, each at its newest published revision or at the one of `revisions` that is its own
 * @property {(signal: AbortSignal) => Promise<ReadOutcome<import('./kanban-control.js').Control>>} control the
 *   viewer's machines, and what was asked of them
 * @property {(run: string, ask: number, signal: AbortSignal) => Promise<ReadOutcome<import('./kanban-machine-answer.js').MachineAnswer | null>>} answer
 *   what the machine of a run answered to an ask; `null` while it did not
 * @property {(listener: string, ask: number, signal: AbortSignal) => Promise<ReadOutcome<import('./machine-setup.js').SetupAnswer | null>>} setup
 *   what a checkout that listens answered of how its runs work; `null` while it did not
 * @property {(listener: string, ask: number, signal: AbortSignal) => Promise<ReadOutcome<import('./machine-sealed.js').SealedAnswer | null>>} sealed
 *   what it answered to what only it can open; `null` while it did not
 * @property {(asks: string, ask: number, signal: AbortSignal) => Promise<ReadOutcome<import('./machine-files.js').Named | null>>} files
 *   the files a machine named to a question of a run or of a checkout, whose questions are at `asks`; `null`
 *   while it did not
 * @property {(signal: AbortSignal) => Promise<ReadOutcome<readonly import('./saved-texts.js').SavedText[]>>} savedTexts
 *   the texts the viewer saved for themself
 * @property {(signal: AbortSignal) => Promise<ReadOutcome<readonly import('./kanban-labels.js').ProjectLabel[]>>} labels
 *   those the project keeps
 * @property {(asked: import('./run-list.js').Asked, signal: AbortSignal) => Promise<ReadOutcome<import('./run-list.js').RunList>>} runs
 * @property {(change: Change) => Promise<ChangeOutcome>} send
 * @property {(to: Upload, content: Blob, signal: AbortSignal) => Promise<ChangeOutcome>} upload
 * @property {(href: string, signal: AbortSignal) => Promise<ReadOutcome<string>>} text what a text file holds
 */

/**
 * Where a file goes: the method and the path of the request whose body is what it holds.
 * @typedef {{ method: 'POST' | 'PUT', path: string }} Upload
 */

/**
 * What the door is opened with.
 * @typedef {object} GatewayOptions
 * @property {string} base the path every address of the board's API starts with
 * @property {string} token the token of the page's form
 * @property {string} member the member the page was drawn for
 * @property {typeof fetch} [fetchImpl]
 * @property {number} [timeoutMs]
 * @property {number} [fileTimeoutMs]
 */

/** @type {ChangeOutcome} */
const UNREADABLE = Object.freeze({
  kind: 'refused', code: 'unreadable', message: 'It could not be read on this computer. Choose it again.', details: {},
});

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
export function kanbanGateway({ base, token, member, fetchImpl = fetch, timeoutMs = TIMEOUT_MS, fileTimeoutMs = FILE_TIMEOUT_MS }) {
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
        console.error('yw: the server answered the board in a shape this page does not know', url, error);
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

  /**
   * Asks for a change, once.
   * @param {string} path
   * @param {{ method: Change['method'], type: string, body: BodyInit | null, signal: AbortSignal }} asked
   * @returns {Promise<ChangeOutcome>}
   */
  const ask = async (path, { method, type, body, signal }) => {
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
    board: (signal) => read('/kanban', parseBoard, signal),
    item: (id, signal) => read(`/kanban/items/${id}`, parseItem, signal),
    steps: ({ run, helper }, side, signal) => {
      const asked = { ...side, ...(helper === null ? {} : { agent: helper }) };
      const query = new URLSearchParams(Object.entries(asked).map(([name, value]) => [name, String(value)]));
      return read(`/runs/${encodeURIComponent(run)}/steps?${query}`, parseSteps, signal);
    },
    changes: (run, signal) => read(`/runs/${encodeURIComponent(run)}/changes`, parseChanges, signal),
    reviewers: (run, signal) => read(`/runs/${encodeURIComponent(run)}/reviewers`, parseReviewers, signal),
    impact: (item, revisions, signal) => {
      const query = revisions.length === 0 ? '' : `?${new URLSearchParams({ revision: revisions.join(',') })}`;
      return read(`/kanban/items/${item}/impact${query}`, parseImpact, signal);
    },
    control: (signal) => read('/run-control', parseControl, signal),
    answer: (run, ask, signal) => read(`/runs/${encodeURIComponent(run)}/asks/${ask}`, parseAnswer, signal),
    setup: (listener, ask, signal) => read(`/run-listeners/${encodeURIComponent(listener)}/asks/${ask}`, parseSetupAnswer, signal),
    sealed: (listener, ask, signal) => read(`/run-listeners/${encodeURIComponent(listener)}/asks/${ask}`, parseSealedAnswer, signal),
    files: (asks, ask, signal) => read(`${asks}/${ask}`, parseNamed, signal),
    savedTexts: (signal) => read('/texts', parseTexts, signal),
    labels: (signal) => read('/labels', parseLabels, signal),
    runs: (asked, signal) => read(listPath(asked), parseRunList, signal),
    send: ({ method, path, body }) => ask(path, {
      method,
      type: 'application/json',
      body: body === undefined ? null : JSON.stringify(body),
      signal: AbortSignal.timeout(timeoutMs),
    }),
    upload: async ({ method, path }, content, signal) => {
      /** @type {ArrayBuffer} */
      let body;
      try {
        body = await content.arrayBuffer();
      } catch {
        return UNREADABLE;
      }
      return ask(path, {
        method,
        type: 'application/octet-stream',
        body,
        signal: AbortSignal.any([signal, AbortSignal.timeout(fileTimeoutMs)]),
      });
    },
    text: (href, signal) => get(href, 'text/plain', (response) => response.text(), signal),
  };
}
