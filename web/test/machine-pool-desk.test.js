// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { kanbanGateway } from '../src/kanban-gateway.js';
import { machineCodes } from '../src/machine-codes.js';
import { commandsDesk } from '../src/machine-commands-desk.js';
import { poolDesk } from '../src/machine-pool-desk.js';
import { sealing } from '../src/machine-seal.js';
import { machine } from './kanban-sample.js';
import { stands as commandsStand } from './machine-commands-sample.js';
import { fields, stands, standsWithout } from './machine-pool-sample.js';

const MACHINE = machine();
const LISTENER = MACHINE.listener;
const CODE = 'ABCD-EFGH-JKLM-NPQR';
const ANOTHER_CODE = '2345-6789-ABCD-EFGH';

/** How long the page waits before it asks once more how far the worktrees are, at least. */
const LEAST_WAIT = 10_000;

const seals = sealing({ subtle: crypto.subtle, random: (bytes) => crypto.getRandomValues(bytes) });

/** @param {number} status @param {unknown} body */
const response = (status, body) => new Response(JSON.stringify(body), { status });

/** @param {string} code */
const refusal = (code) => ({ error: { code, message: 'It cannot be.', details: {} } });

/** Lets what is ready to run do so. */
const breath = () => new Promise((resolve) => setTimeout(resolve, 0));

/** Waits until something is so. @param {() => boolean} isSo */
const until = async (isSo) => {
  for (const began = Date.now(); !isSo();) {
    assert.ok(Date.now() - began < 5000, `it never came to ${isSo}`);
    await breath();
  }
  await breath();
};

/**
 * Both sealed forms of a page, whose asks reach a machine that takes them with its code. `there.says` is what
 * it answers, by what is asked about: a text for a refusal of the server.
 */
function page() {
  const there = {
    code: CODE,
    /** @type {Record<string, unknown>} */
    says: { commands: { stands: commandsStand() }, pool: { stands: stands() } },
    isSlow: false,
  };
  const seen = { isHidden: false, changes: 0 };
  /** @type {Record<string, unknown>[]} */
  const asked = [];
  /** @type {unknown[]} */
  const answers = [];
  /** The long waits, which a case ends itself. @type {Map<number, { run: () => void, ms: number }>} */
  const waits = new Map();
  /** @type {typeof fetch} */
  const fetchImpl = async (url, init) => {
    if (init?.method !== 'POST') {
      return response(200, { answer: there.isSlow ? null : answers[Number(String(url).split('/').at(-1)) - 1] });
    }
    const seal = await seals.open(seals.codeOf(there.code) ?? '', LISTENER);
    const opened = await seal.openAsk(JSON.parse(String(init.body)).sealed);
    if (opened === null) {
      return response(201, { ask: answers.push('not_opened') });
    }
    const wants = JSON.parse(new TextDecoder().decode(opened.body));
    asked.push(wants);
    const says = there.says[wants.about];
    if (typeof says === 'string') {
      return response(409, refusal(says));
    }
    return response(201, { ask: answers.push({ sealed: await seal.sealAnswer(opened.number, new TextEncoder().encode(JSON.stringify({ [wants.about]: says }))) }) });
  };
  const gateway = kanbanGateway({ base: '/api', token: 'token', member: 'alice', fetchImpl });
  let [keys, handles] = [0, 0];
  const deps = {
    send: gateway.send,
    sealed: gateway.sealed,
    sealing: seals,
    codes: machineCodes(),
    timer: {
      set: (/** @type {() => void} */ run, /** @type {number} */ ms) => {
        handles += 1;
        if (ms < LEAST_WAIT) {
          setTimeout(run, 0);
        } else {
          waits.set(handles, { run, ms });
        }
        return handles;
      },
      clear: (/** @type {number} */ handle) => {
        waits.delete(handle);
      },
    },
    newKey: () => {
      keys += 1;
      return `key-${keys}`;
    },
    onChange: () => {
      seen.changes += 1;
    },
    onSaved: () => {},
    onSignedOut: () => assert.fail('nobody is signed out'),
  };
  const commands = commandsDesk(deps);
  const pools = poolDesk({ ...deps, hidden: () => seen.isHidden });
  /** Ends the one wait there is. */
  const goesOn = () => {
    const [[handle, wait] = assert.fail('nothing waits'), ...others] = waits;
    assert.equal(others.length, 0);
    waits.delete(handle);
    wait.run();
  };
  /** Does what has the machine told how far the worktrees are, and waits for that. @param {() => void} act */
  const told = async (act) => {
    const { changes } = seen;
    act();
    await until(() => seen.changes > changes);
  };
  const form = () => {
    const card = pools.opened()[0]?.card;
    if (card?.kind !== 'form') {
      throw new Error(`no form is open: ${JSON.stringify(card)}`);
    }
    return card;
  };
  /** Opens the form of the pool with the code. */
  const open = async () => {
    await pools.open(MACHINE);
    pools.typeCode(LISTENER, CODE);
    await pools.again(LISTENER);
    return form();
  };
  return { there, seen, asked, waits, commands, pools, goesOn, told, form, open };
}

/** The pool as it stands while its worktrees are prepared, so many of them ready. @param {number} ready @param {object} [over] */
const preparing = (ready, over = {}) => ({ stands: stands({ worktrees: { ready, preparing: true }, ...over }) });

test('the code typed for one form opens the other, and one the machine has no more is asked for in both', async () => {
  const at = page();
  await at.open();
  assert.deepEqual(at.asked, [{ about: 'pool', want: 'read' }]);
  at.pools.close(LISTENER);
  await at.commands.open(MACHINE);
  assert.equal(at.commands.opened()[0]?.card.kind, 'form');
  at.commands.close(LISTENER);

  at.there.code = ANOTHER_CODE;
  await at.commands.open(MACHINE);
  assert.equal(at.commands.code(LISTENER).refused?.why, 'restarted');
  at.commands.close(LISTENER);
  await at.pools.open(MACHINE);
  assert.deepEqual(at.pools.opened()[0]?.card, { kind: 'closed', why: 'no_code' });
});

test('once a pool is saved the page asks on how far its worktrees are, seldom and while it is seen, until that ends', async () => {
  const at = page();
  at.there.says.pool = { stands: standsWithout() };
  await at.open();
  at.pools.type(LISTENER, (typed) => ({ ...typed, count: '3', prepare: './scripts/prepare', reset: './scripts/reset' }));
  at.there.says.pool = preparing(0, { left_in: '/home/alice/widgets-worktrees' });
  await at.pools.save(LISTENER);
  assert.deepEqual([at.pools.isSaved(LISTENER), at.pools.pool(LISTENER)], [true, { count: 3, ready: 0, isPreparing: true, isTold: true, leftIn: '/home/alice/widgets-worktrees' }]);
  assert.ok([...at.waits.values()].every(({ ms }) => ms >= LEAST_WAIT) && at.waits.size === 1);

  at.there.says.pool = preparing(1);
  await at.told(at.goesOn);
  assert.deepEqual([at.pools.pool(LISTENER)?.ready, at.pools.pool(LISTENER)?.leftIn], [1, '/home/alice/widgets-worktrees'], 'where the old ones stay is told once and stays said');

  const asks = at.asked.length;
  at.seen.isHidden = true;
  at.goesOn();
  await breath();
  assert.deepEqual([at.asked.length, at.waits.size], [asks, 0], 'nobody sees the page');
  at.seen.isHidden = false;
  at.there.says.pool = { stands: stands({ worktrees: { ready: 2, preparing: false } }) };
  await at.told(at.pools.wake);
  assert.deepEqual([at.asked.length, at.pools.pool(LISTENER)?.ready, at.pools.pool(LISTENER)?.isPreparing], [asks + 1, 2, false]);
  assert.equal(at.waits.size, 0, 'it is over');
});

test('asking how far the worktrees are changes nothing that is typed, and goes on for no form that was left', async () => {
  const at = page();
  at.there.says.pool = preparing(1);
  await at.open();
  at.pools.type(LISTENER, (typed) => ({ ...typed, count: '4' }));
  const typed = at.form();
  at.there.says.pool = preparing(2, { digest: 'b'.repeat(64), says: { fields: fields({ count: 5 }) } });
  await at.told(at.goesOn);
  assert.deepEqual([at.form(), at.pools.pool(LISTENER)?.ready], [typed, 2]);

  at.pools.close(LISTENER);
  assert.deepEqual([at.waits.size, at.pools.pool(LISTENER)], [0, null]);
});

test('a machine that does not tell how far it is once is said not to, and one that listens no more is asked no more', async () => {
  const at = page();
  at.there.says.pool = preparing(1);
  await at.open();
  at.there.says.pool = 'nobody_listens';
  await at.told(at.goesOn);
  assert.deepEqual([at.pools.pool(LISTENER)?.isTold, at.pools.pool(LISTENER)?.ready, at.waits.size], [false, 1, 0]);
});

test('a listener that was started again while its worktrees are prepared still asks for its new code when the form is saved', async () => {
  const at = page();
  at.there.says.pool = preparing(1);
  await at.open();
  at.pools.type(LISTENER, (typed) => ({ ...typed, count: '4' }));
  at.there.code = ANOTHER_CODE;
  await at.told(at.goesOn);
  assert.equal(at.form().unsaved, null);
  await at.pools.save(LISTENER);
  assert.deepEqual([at.form().unsaved, at.pools.code(LISTENER).refused?.why], [{ is: 'unknown', key: 'key-1', why: 'not_opened' }, 'restarted']);
});

test('one ask is under way at a time: a change does not wait for how far the worktrees are', async () => {
  const at = page();
  at.there.says.pool = preparing(1);
  await at.open();
  at.pools.type(LISTENER, (typed) => ({ ...typed, count: '4' }));
  at.there.isSlow = true;
  at.goesOn();
  await until(() => at.asked.length === 2);
  at.there.isSlow = false;
  at.there.says.pool = preparing(2, { says: { fields: fields({ count: 4 }) } });
  await at.pools.save(LISTENER);
  await breath();
  assert.deepEqual([at.pools.isSaved(LISTENER), at.pools.pool(LISTENER)?.count, at.waits.size], [true, 4, 1]);
});
