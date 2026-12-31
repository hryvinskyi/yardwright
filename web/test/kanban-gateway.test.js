import assert from 'node:assert/strict';
import { test } from 'node:test';

import { kanbanGateway } from '../src/kanban-gateway.js';
import { isUnsent } from '../src/server-door.js';

/**
 * A door over a server that answers as told, and the requests it was sent.
 * @param {() => Response | Promise<Response>} answer
 * @param {{ isLost?: () => boolean }} [given]
 */
function door(answer, given = {}) {
  /** @type {{ url: string, init: RequestInit }[]} */
  const sent = [];
  const gateway = kanbanGateway({
    base: '/ui/api',
    token: 'form-token',
    member: '7',
    ...given,
    fetchImpl: async (url, init) => {
      sent.push({ url: String(url), init: init ?? {} });
      return answer();
    },
  });
  return { gateway, sent };
}

/** @param {number} status @param {unknown} body */
const json = (status, body) => () => new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });

/** @param {string} code */
const error = (code) => ({ error: { code, message: 'Refused.', details: { holder: 'bob' } } });

const CHANGE = /** @type {const} */ ({ method: 'POST', path: '/items/7/release', body: {} });

test('a change is sent once, under the token of the page', async () => {
  const { gateway, sent } = door(json(200, { released: true }));
  assert.deepEqual(await gateway.send(CHANGE), { kind: 'ok', body: { released: true } });

  assert.equal(sent.length, 1);
  assert.equal(sent[0]?.url, '/ui/api/items/7/release');
  assert.equal(new Headers(sent[0]?.init.headers).get('x-form-token'), 'form-token');
});

/** @type {[string, () => Response | Promise<Response>, string][]} */
const CHANGES = [
  ['refused in the server’s words', json(409, error('held')), 'refused'],
  ['refused because the session ended', json(401, error('unauthorized')), 'signed-out'],
  ['cut off by the server’s time limit', json(503, error('timeout')), 'unknown'],
  ['broken in the middle of the work', json(500, error('internal')), 'unknown'],
  ['answered by something that is not yw', () => new Response('<h1>Bad gateway</h1>', { status: 502 }), 'unknown'],
  ['never answered', () => Promise.reject(new TypeError('network')), 'unknown'],
];

for (const [what, answer, kind] of CHANGES) {
  test(`a change ${what} is ${kind}, and is not sent again`, async () => {
    const { gateway, sent } = door(answer);
    assert.equal((await gateway.send(CHANGE)).kind, kind);
    assert.equal(sent.length, 1);
  });
}

test('while the server is lost a change is refused here, and a read goes', async () => {
  let isLost = true;
  const { gateway, sent } = door(json(200, { released: true }), { isLost: () => isLost });
  const outcome = await gateway.send(CHANGE);
  assert.deepEqual([outcome.kind, isUnsent(outcome), sent.length], ['refused', true, 0]);
  await gateway.item(7, new AbortController().signal);
  assert.equal(sent.length, 1);
  isLost = false;
  assert.equal(isUnsent(await gateway.send(CHANGE)), false);
  assert.equal(sent.length, 2);
});

test('a refusal keeps its code and what it is about', async () => {
  const { gateway } = door(json(409, error('held')));
  assert.deepEqual(await gateway.send(CHANGE), { kind: 'refused', code: 'held', message: 'Refused.', details: { holder: 'bob' } });
});

/** @type {[string, () => Response | Promise<Response>, string][]} */
const READS = [
  ['of an item the project does not have', json(404, error('not_found')), 'missing'],
  ['after the session ended', json(401, error('unauthorized')), 'signed-out'],
  ['that the server failed', json(500, error('internal')), 'failed'],
  ['that never arrived', () => Promise.reject(new TypeError('network')), 'failed'],
];

for (const [what, answer, kind] of READS) {
  test(`a read ${what} is ${kind}`, async () => {
    const { gateway } = door(answer);
    assert.equal((await gateway.item(7, new AbortController().signal)).kind, kind);
  });
}

test('a read names the member the page was drawn for', async () => {
  const { gateway, sent } = door(json(404, error('not_found')));
  await gateway.board(new AbortController().signal);
  assert.equal(new Headers(sent[0]?.init.headers).get('x-page-member'), '7');
});

test('a read given up by the page is no failure to show', async () => {
  const given = new AbortController();
  const { gateway } = door(() => {
    given.abort();
    return Promise.reject(new DOMException('aborted', 'AbortError'));
  });
  await assert.rejects(gateway.board(given.signal), { name: 'AbortError' });
});

const TO = /** @type {const} */ ({ method: 'PUT', path: '/runs/r-1/words/pictures/k1?name=a.png' });

test('a file goes as its bytes, to its place and under the token of the page', async () => {
  const { gateway, sent } = door(json(201, { file: { id: 3 } }));
  const answer = await gateway.upload(TO, new Blob(['a;b']), new AbortController().signal);
  assert.deepEqual(answer, { kind: 'ok', body: { file: { id: 3 } } });
  const [{ url, init } = { url: '', init: {} }] = sent;
  assert.deepEqual([init.method, url], ['PUT', '/ui/api/runs/r-1/words/pictures/k1?name=a.png']);
  assert.equal(new Headers(init.headers).get('x-form-token'), 'form-token');
  assert.equal(new Headers(init.headers).get('content-type'), 'application/octet-stream');
  assert.equal(await new Response(init.body).text(), 'a;b');
});

test('a file that cannot be read on the computer any more is refused before anything is sent', async () => {
  const { gateway, sent } = door(json(201, {}));
  const moved = /** @type {Blob} */ ({ arrayBuffer: () => Promise.reject(new DOMException('moved', 'NotReadableError')) });
  assert.equal((await gateway.upload(TO, moved, new AbortController().signal)).kind, 'refused');
  assert.equal(sent.length, 0);
});
