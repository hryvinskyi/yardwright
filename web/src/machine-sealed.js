// @ts-check
/**
 * Asking a machine something that nobody between the page and the machine reads: the ask goes sealed, and so
 * does the answer, which opens only as the answer to that very ask. Of what comes without a seal two answers
 * are taken, both of which say that the machine opened nothing. Whoever has the token of the member can
 * write these as well, so neither tells whether a change was made; any other counts as no answer.
 */

import { askMachine } from './machine-ask.js';
import { ContractError, nullable, oneOf, oneWay, record, text } from './shape.js';

/** Why a machine opened nothing: it takes no commands from the browser, or has another code. @typedef {'commands' | 'not_opened'} Unopened */

/** What stands in the answer to a sealed ask, before it is opened. @typedef {{ kind: 'sealed', sealed: string } | { kind: 'closed', why: Unopened }} SealedAnswer */

/**
 * What a sealed ask came to when there is nothing to read: the machine opened nothing, or, `unread`, this
 * page does not know what the machine wrote.
 * @typedef {{ kind: 'closed', why: Unopened | 'unread' }} Unread
 */

/** @type {import('./shape.js').Parse<SealedAnswer>} */
const answer = oneWay(/** @type {Record<string, (rest: unknown, path: string) => SealedAnswer>} */ ({
  sealed: (rest, path) => ({ kind: 'sealed', sealed: text(rest, path) }),
  closed: (rest, path) => ({ kind: 'closed', why: oneOf(/** @type {const} */ (['commands']))(rest, path) }),
  not_opened: () => ({ kind: 'closed', why: 'not_opened' }),
}));

/**
 * What came back for a sealed ask; `null` while nothing did.
 * @param {unknown} body the parsed JSON
 * @returns {SealedAnswer | null}
 * @throws {ContractError} when the answer is none of those that are taken
 */
export const parseSealedAnswer = (body) => nullable(answer)(record(body, '$').answer, '$.answer');

/**
 * What was opened, read by `parse`. What this page does not know is told apart from no answer: the machine
 * may have done what it was asked.
 * @template A
 * @param {Uint8Array<ArrayBuffer>} bytes
 * @param {(opened: unknown) => A} parse
 * @returns {A | Unread}
 */
function readOpened(bytes, parse) {
  try {
    return parse(JSON.parse(new TextDecoder().decode(bytes)));
  } catch (error) {
    if (!(error instanceof ContractError || error instanceof SyntaxError)) {
      throw error;
    }
    // The message of a `SyntaxError` quotes the text, which is not for the console.
    console.error('yw: a machine answered what this page does not know', error instanceof ContractError ? error.message : error.name);
    return { kind: 'closed', why: 'unread' };
  }
}

/**
 * Asks what only the machine can open, and waits for its answer.
 * @template A
 * @template H
 * @param {{
 *   send: import('./kanban-gateway.js').KanbanGateway['send'],
 *   sealed: import('./kanban-gateway.js').KanbanGateway['sealed'],
 *   timer: import('./coalesce.js').Timer<H>,
 *   open: () => Promise<import('./machine-seal.js').Seal>,
 *   parse: (opened: unknown) => A,
 * }} deps `open` makes the seal of the code that the person typed
 * @param {string} listener
 * @param {Readonly<Record<string, unknown>>} wants
 * @param {AbortSignal} signal
 * @returns {Promise<import('./machine-ask.js').Heard<A | Unread>>}
 */
export async function askSealed({ send, sealed, timer, open, parse }, listener, wants, signal) {
  /** How the answer to this ask is opened. @type {(text: string) => Promise<Uint8Array<ArrayBuffer> | null>} */
  let unseal = async () => null;
  /** @param {number} ask @returns {Promise<import('./kanban-gateway.js').ReadOutcome<A | Unread | null>>} */
  const read = async (ask) => {
    const heard = await sealed(listener, ask, signal);
    if (heard.kind !== 'ok') {
      return heard;
    }
    const { value } = heard;
    if (value === null || value.kind === 'closed') {
      return { kind: 'ok', value };
    }
    const opened = await unseal(value.sealed);
    return opened === null ? { kind: 'failed' } : { kind: 'ok', value: readOpened(opened, parse) };
  };
  return askMachine({
    make: async () => {
      const seal = await open();
      const asked = await seal.sealAsk(new TextEncoder().encode(JSON.stringify(wants)));
      unseal = (text) => seal.openAnswer(asked.number, text);
      return send({ method: 'POST', path: `/run-listeners/${listener}/asks`, body: { want: 'sealed', sealed: asked.sealed } });
    },
    read,
    timer,
    // The machine may be at the change by now, whoever sees the page.
    leaves: () => false,
  }, signal);
}
