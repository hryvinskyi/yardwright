// @ts-check
/** The desk of a sealed form for the tests of one, whose asks reach a machine that a case plays. */

import { kanbanGateway } from '../src/kanban-gateway.js';
import { machineCodes } from '../src/machine-codes.js';
import { sealing } from '../src/machine-seal.js';
import { machine } from './kanban-sample.js';

const LISTENER = machine().listener;

/** The code that the terminal of the machine shows. */
export const CODE = 'ABCD-EFGH-JKLM-NPQR';

export const ANOTHER_CODE = '2345-6789-ABCD-EFGH';

/**
 * What comes of an ask: what the machine writes under the seal; what stands in the answer without one; or an
 * answer of the server itself, to the ask or, `gone`, to whoever looks for what came of it.
 * @typedef {{ sealed: unknown } | { plain: unknown } | { refused: string } | { gone: true }} Turn
 */

/** @type {Turn} */
export const SILENT = { gone: true };

const seals = sealing({ subtle: crypto.subtle, random: (bytes) => crypto.getRandomValues(bytes) });

/** @param {string} code */
const sealOf = (code) => seals.open(seals.codeOf(code) ?? '', LISTENER);

/** @param {number} status @param {unknown} body */
const response = (status, body) => new Response(JSON.stringify(body), { status });

/** @param {string} code */
const refusal = (code) => ({ error: { code, message: 'It cannot be.', details: {} } });

/**
 * A desk whose asks reach a machine that takes them with its code, and come to these, one after the other. What
 * does not open there is no turn: the machine says so.
 * @template F
 * @template C
 * @template U
 * @template D
 * @param {(deps: import('../src/machine-sealed-desk.js').SealedDeskDeps<void>) => D & Pick<import('../src/machine-sealed-desk.js').SealedActs, 'code' | 'typeCode' | 'again'> & {
 *   opened: () => readonly { card: import('../src/machine-form-desk.js').Card<F, C, U> }[],
 * }} make
 * @param {readonly Turn[]} turns
 */
export function playedDesk(make, turns) {
  const seen = { saved: 0, signedOut: 0 };
  const there = { code: CODE };
  /** What was asked for, as the machine read it. @type {Record<string, unknown>[]} */
  const asked = [];
  /** @type {unknown[]} */
  const answers = [];
  /** @type {typeof fetch} */
  const fetchImpl = async (url, init) => {
    if (init?.method !== 'POST') {
      const answer = answers[Number(String(url).split('/').at(-1)) - 1];
      return answer === SILENT ? response(404, refusal('not_found')) : response(200, { answer });
    }
    const seal = await sealOf(there.code);
    const opened = await seal.openAsk(JSON.parse(String(init.body)).sealed);
    if (opened === null) {
      return response(201, { ask: answers.push('not_opened') });
    }
    asked.push(JSON.parse(new TextDecoder().decode(opened.body)));
    const turn = turns[asked.length - 1] ?? SILENT;
    if ('refused' in turn) {
      return response(409, refusal(turn.refused));
    }
    const answer = 'gone' in turn ? turn : 'plain' in turn
      ? turn.plain
      : { sealed: await seal.sealAnswer(opened.number, new TextEncoder().encode(JSON.stringify(turn.sealed))) };
    return response(201, { ask: answers.push(answer) });
  };
  const gateway = kanbanGateway({ base: '/api', token: 'token', member: 'alice', fetchImpl });
  let keys = 0;
  const one = make({
    send: gateway.send,
    sealed: gateway.sealed,
    sealing: seals,
    codes: machineCodes(),
    timer: { set: (run) => queueMicrotask(run), clear: () => {} },
    newKey: () => {
      keys += 1;
      return `key-${keys}`;
    },
    onChange: () => {},
    onSaved: () => {
      seen.saved += 1;
    },
    onSignedOut: () => {
      seen.signedOut += 1;
    },
  });
  const card = () => one.opened()[0]?.card;
  const form = () => {
    const now = card();
    if (now?.kind !== 'form') {
      throw new Error(`no form is open: ${JSON.stringify(now)}`);
    }
    return now;
  };
  /** Has the person type a code and send it. @param {string} code */
  const enters = async (code) => {
    one.typeCode(LISTENER, code);
    await one.again(LISTENER);
  };
  return { one, there, asked, seen, card, form, enters, why: () => one.code(LISTENER).refused?.why };
}
