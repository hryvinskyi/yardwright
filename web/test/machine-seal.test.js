import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

import { sealing } from '../src/machine-seal.js';
import { record, text } from '../src/shape.js';

/** What both halves of the seal write and read alike; its bytes are written as hexadecimal. */
const SAMPLE = (() => {
  const all = record(JSON.parse(readFileSync(new URL('../../crates/client/tests/data/sealing.json', import.meta.url), 'utf8')), '$');
  const sealed = (/** @type {'ask' | 'answer'} */ name) => {
    const one = record(all[name], `$.${name}`);
    return { nonce: bytes(text(one.nonce, '$.nonce')), body: bytes(text(one.body, '$.body')), sealed: text(one.sealed, '$.sealed') };
  };
  return {
    code: text(all.code, '$.code'),
    checkout: text(all.checkout, '$.checkout'),
    number: text(all.number, '$.number'),
    ask: sealed('ask'),
    answer: sealed('answer'),
    askWithoutANumber: text(all.ask_without_a_number, '$.ask_without_a_number'),
  };
})();
const ANOTHER_CODE = '7KQ2-M9XD-RT4H-B3WQ';
const ANOTHER_CHECKOUT = '3f9a0c5de17b4826a0d4c1b7e95f2807';

/** @param {string} hex */
function bytes(hex) {
  return Uint8Array.from(hex.match(/../g) ?? [], (pair) => Number.parseInt(pair, 16));
}

/**
 * Randomness that gives these bytes, one after the other.
 * @param {...Uint8Array} given
 */
function giving(...given) {
  return (/** @type {Uint8Array<ArrayBuffer>} */ into) => {
    const next = given.shift();
    assert.equal(next?.length, into.length, 'as many bytes as were asked for');
    into.set(next ?? []);
    return into;
  };
}

/**
 * The seal of a code as a person types it.
 * @param {{ code?: string, checkout?: string, random?: (bytes: Uint8Array<ArrayBuffer>) => Uint8Array<ArrayBuffer>, subtle?: SubtleCrypto }} [differs]
 */
async function sealOf({ code = SAMPLE.code, checkout = SAMPLE.checkout, random = giving(), subtle = crypto.subtle } = {}) {
  const { codeOf, open } = sealing({ subtle, random });
  const signs = codeOf(code);
  assert.ok(signs !== null, 'the code is read');
  return open(signs, checkout);
}

test('what the page seals with the numbers of the sample is the text of the sample', async () => {
  const { number, ask, answer } = SAMPLE;
  const asking = await sealOf({ random: giving(bytes(number), ask.nonce) });
  assert.deepEqual(await asking.sealAsk(ask.body), { number, sealed: ask.sealed });
  const answering = await sealOf({ random: giving(answer.nonce) });
  assert.equal(await answering.sealAnswer(number, answer.body), answer.sealed);
});

test('the page opens the text of the sample to its number and its body', async () => {
  const seal = await sealOf();
  assert.deepEqual(await seal.openAsk(SAMPLE.ask.sealed), { number: SAMPLE.number, body: SAMPLE.ask.body });
  assert.deepEqual(await seal.openAnswer(SAMPLE.number, SAMPLE.answer.sealed), SAMPLE.answer.body);
});

test('a sealed body of no bytes, the shortest text there is, opens on the page', async () => {
  const seal = await sealOf({ random: giving(SAMPLE.answer.nonce) });
  const sealed = await seal.sealAnswer(SAMPLE.number, new Uint8Array());
  assert.deepEqual(await seal.openAnswer(SAMPLE.number, sealed), new Uint8Array());
});

test('another code, checkout, direction or number opens nothing on the page', async () => {
  const { number, ask, answer } = SAMPLE;
  const right = await sealOf();
  assert.ok((await right.openAsk(ask.sealed)) !== null);
  assert.ok((await right.openAnswer(number, answer.sealed)) !== null);

  for (const differs of [{ code: ANOTHER_CODE }, { checkout: ANOTHER_CHECKOUT }]) {
    const wrong = await sealOf(differs);
    assert.equal(await wrong.openAsk(ask.sealed), null, JSON.stringify(differs));
    assert.equal(await wrong.openAnswer(number, answer.sealed), null, JSON.stringify(differs));
  }
  assert.equal(await right.openAsk(answer.sealed), null, 'an answer');
  assert.equal(await right.openAnswer(number, ask.sealed), null, 'an ask');
  assert.equal(await right.openAnswer('07'.repeat(16), answer.sealed), null, 'another number');
});

test('a text that is not as it was sealed does not open on the page', async () => {
  const seal = await sealOf();
  const { sealed } = SAMPLE.ask;
  assert.ok((await seal.openAsk(sealed)) !== null);
  for (const [changed, what] of /** @type {const} */ ([
    [sealed.replace('Vx6', 'Vx7'), 'one sign changed'],
    ['', 'shorter than a nonce'],
    ['A'.repeat(36), 'shorter than a nonce and a tag'],
    [sealed.replace('-', '.'), 'a sign of no alphabet'],
    [`${sealed}=`, 'padding'],
    [`${sealed}AA`, 'as many signs as no bytes are written with'],
    [sealed.replace(/k$/, 'l'), 'bits after the last byte'],
    [SAMPLE.askWithoutANumber, 'no whole number inside'],
  ])) {
    assert.notEqual(changed, sealed, what);
    assert.equal(await seal.openAsk(changed), null, what);
  }
});

test('a failure of the browser is not taken for a text that does not open', async () => {
  const broken = new Error('no such operation here');
  const subtle = new Proxy(crypto.subtle, {
    get: (real, name) => (name === 'decrypt' ? () => Promise.reject(broken) : Reflect.get(real, name).bind(real)),
  });
  const seal = await sealOf({ subtle });
  await assert.rejects(seal.openAsk(SAMPLE.ask.sealed), broken);
});

test('a typed code of a machine is read whatever its spacing and case, and nothing else is a code', () => {
  const { codeOf } = sealing({ subtle: crypto.subtle, random: giving() });
  assert.equal(codeOf(' 7kq2m9xd rt4h--b3wp '), '7KQ2M9XDRT4HB3WP');
  assert.equal(codeOf('2345-6789-ABCD-EFGH'), '23456789ABCDEFGH');
  assert.equal(codeOf('JKLM-NPQR-STUV-WXYZ'), 'JKLMNPQRSTUVWXYZ');
  for (const typed of [
    '7KQ2-M9XD-RT4H-B3W',
    '7KQ2-M9XD-RT4H-B3WPP',
    '0KQ2-M9XD-RT4H-B3WP',
    '1KQ2-M9XD-RT4H-B3WP',
    'IKQ2-M9XD-RT4H-B3WP',
    'OKQ2-M9XD-RT4H-B3WP',
    // A letter that becomes an S of the alphabet when it is made a capital.
    'ſKQ2-M9XD-RT4H-B3WP',
  ]) {
    assert.equal(codeOf(typed), null, typed);
  }
});
