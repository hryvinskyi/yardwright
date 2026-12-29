import assert from 'node:assert/strict';
import { test } from 'node:test';

import { machineFiles, parseNamed } from '../src/machine-files.js';
import { ContractError } from '../src/shape.js';
import { settle } from './kanban-harness.js';
import { machine } from './kanban-sample.js';

/** @typedef {import('../src/kanban-gateway.js').ChangeOutcome} ChangeOutcome */
/** @typedef {import('../src/kanban-control.js').Machine} Machine */
/** @template T @typedef {import('../src/kanban-gateway.js').ReadOutcome<T>} ReadOutcome */
/** @typedef {ReadOutcome<import('../src/machine-files.js').Named | null>} Read */

const mac = machine({ namesFiles: true });

/** @param {string} run @returns {import('../src/files-place.js').Whose} */
const ofRun = (run) => ({ kind: 'run', run, near: mac.id });
const FIRST = ofRun('r-first');
const SECOND = ofRun('r-second');

/** @param {readonly string[]} names @param {boolean} [whole] @returns {Read} */
const named = (names, whole = true) => ({ kind: 'ok', value: { names, whole } });

/** The files of machines that a test answers for. @param {readonly Machine[]} [machines] */
async function desk(machines = [mac]) {
  /** What the server does with what it is asked next. */
  const server = {
    control: /** @type {ReadOutcome<import('../src/kanban-control.js').Control>} */ ({ kind: 'ok', value: { machines, orders: [] } }),
    refusal: /** @type {ChangeOutcome | null} */ (null),
  };
  const seen = { at: 0, hidden: false, reads: 0, signedOut: 0, changes: 0 };
  /** @type {{ path: string, body: unknown }[]} */
  const sent = [];
  /** @type {((outcome: Read) => void)[]} */
  const waiting = [];
  const files = machineFiles({
    control: async () => {
      seen.reads += 1;
      return server.control;
    },
    send: async ({ path, body }) => {
      sent.push({ path, body });
      return server.refusal ?? { kind: 'ok', body: { ask: sent.length } };
    },
    files: () => new Promise((resolve) => { waiting.push(resolve); }),
    timer: { set: (run) => setImmediate(run), clear: (handle) => clearImmediate(handle) },
    now: () => seen.at,
    hidden: () => seen.hidden,
    onChange: () => { seen.changes += 1; },
    onSignedOut: () => { seen.signedOut += 1; },
  });
  /** What is offered to who types this, once what can happen by itself did. @param {import('../src/files-place.js').Whose} whose @param {string} typed @param {boolean} [isNew] */
  const look = async (whose, typed, isNew = false) => {
    files.seek(whose, typed, isNew);
    await rest();
    // The list of the machines has come, and now they can be asked.
    files.seek(whose, typed, false);
    await rest();
    const { files: found, line, waits } = files.offered(whose, typed);
    return { names: found.map(({ path }) => path), line, waits };
  };
  const rest = async () => {
    await settle();
    await settle();
    await settle();
  };
  return {
    look,
    sent,
    seen,
    server,
    bodies: () => sent.map(({ body }) => body),
    /** @param {Read} outcome */
    async answers(outcome) {
      const next = waiting.shift();
      assert.ok(next !== undefined, 'a question waits');
      next(outcome);
      await rest();
    },
  };
}

const LOOKING = { names: [], line: 'Looking at the files on alice-mac…', waits: true };

test('files are asked for once, and one more time with the word when they are not all and it has three letters', async () => {
  const { look, answers, bodies } = await desk();
  assert.deepEqual(await look(FIRST, '', true), LOOKING);
  assert.deepEqual(await look(FIRST, 'tel'), LOOKING);
  assert.deepEqual(bodies(), [{ want: 'files' }], 'letters typed meanwhile ask nothing');

  await answers(named(['README.md', 'src/task.rs'], false));
  assert.deepEqual(await look(FIRST, 'ta'), {
    names: ['src/task.rs'], line: 'Some of the files on alice-mac. Type 3 letters to look among all of them.', waits: false,
  });
  assert.deepEqual(await look(FIRST, 'tel'), LOOKING);
  assert.deepEqual(bodies(), [{ want: 'files' }, { want: 'files', sought: 'tel' }]);
  await answers(named(['src/tell.rs']));
  assert.deepEqual(await look(FIRST, 'tell'), { names: ['src/tell.rs'], line: 'Files on alice-mac', waits: false });
  assert.equal(bodies().length, 2);
});

test('an answer serves its own run for a minute, also when it came after the person had gone on to another', async () => {
  const { look, answers, sent, seen } = await desk();
  await look(FIRST, '', true);
  assert.deepEqual(await look(SECOND, '', true), LOOKING, 'the second is next');
  assert.equal(sent.length, 1, 'one question at a time');
  await answers(named(['first.md']));
  assert.deepEqual(await look(SECOND, ''), LOOKING);
  assert.deepEqual(sent.map(({ path }) => path), ['/runs/r-first/asks', '/runs/r-second/asks']);
  await answers(named(['second.md']));
  assert.deepEqual((await look(SECOND, '')).names, ['second.md']);

  seen.at = 60_000;
  assert.deepEqual((await look(FIRST, '', true)).names, ['first.md']);
  assert.equal(sent.length, 2);
  seen.at = 60_001;
  assert.deepEqual(await look(FIRST, ''), { ...LOOKING, names: ['first.md'] }, 'an old list is there until the new one is');
  assert.equal(sent.length, 3);
});

test('no line is told of a machine that named every file when none of them fits', async () => {
  const { look, answers } = await desk();
  await look(FIRST, '', true);
  await answers(named(['README.md']));
  assert.deepEqual(await look(FIRST, 'why'), { names: [], line: null, waits: false });
});

/** @param {string} code @returns {ChangeOutcome} */
const refused = (code) => ({ kind: 'refused', code, message: 'Refused.', details: {} });

/** @type {[string, ChangeOutcome | null, Read | null, string][]} */
const FAILURES = [
  ['did not answer in time', null, { kind: 'missing' }, 'No files: alice-mac did not answer.'],
  ['could not make the list', null, named([], false), 'No files: alice-mac could not list them.'],
  ['was not reached, for the server was not', { kind: 'unknown' }, null, 'No files: the server could not be reached.'],
  ['stopped listening meanwhile', refused('nobody_listens'), null, 'No files: nothing listens on your machine. Run yw run listen there.'],
  ['went back to an older yw meanwhile', refused('files_unsupported'), null, 'No files: the yw on alice-mac is too old.'],
];

for (const [what, refusal, answer, line] of FAILURES) {
  test(`a machine that ${what} is not asked again for ten seconds, and the line says why`, async () => {
    const { look, answers, server, sent, seen } = await desk();
    server.refusal = refusal;
    await look(FIRST, '', true);
    if (answer !== null) {
      await answers(answer);
    }
    seen.at = 10_000;
    assert.deepEqual(await look(FIRST, 'ask'), { names: [], line, waits: false });
    assert.deepEqual(await look(FIRST, '', true), { names: [], line, waits: false }, 'a new @ does not ask sooner');
    assert.equal(sent.length, 1);
    server.refusal = null;
    seen.at = 10_001;
    assert.deepEqual(await look(FIRST, ''), LOOKING);
    assert.equal(sent.length, 2);
  });
}

test('files that are known stay when the machine cannot be asked for more', async () => {
  const { look, answers, server } = await desk();
  await look(FIRST, '', true);
  await answers(named(['src/task.rs'], false));
  server.refusal = { kind: 'unknown' };
  assert.deepEqual(await look(FIRST, 'task'), { names: ['src/task.rs'], line: 'Files on alice-mac', waits: false });
  assert.deepEqual(await look(FIRST, 'tell'), { names: [], line: 'No files: the server could not be reached.', waits: false });
});

test('the machines are looked up again for a new @ once that was ten seconds ago', async () => {
  const { look, answers, server, seen } = await desk([]);
  const deaf = { names: [], line: 'No files: nothing listens on your machine. Run yw run listen there.', waits: false };
  assert.deepEqual(await look(FIRST, '', true), deaf);
  server.control = { kind: 'ok', value: { machines: [mac], orders: [] } };
  seen.at = 10_000;
  assert.deepEqual(await look(FIRST, '', true), deaf);
  seen.at = 10_001;
  assert.deepEqual(await look(FIRST, 'a'), deaf, 'one more letter looks up nothing');
  assert.equal(seen.reads, 1);
  assert.deepEqual(await look(FIRST, '', true), LOOKING);
  assert.equal(seen.reads, 2);
  await answers(named([]));
});

test('machines that could not be looked up are looked up again after ten seconds', async () => {
  const { look, server, seen } = await desk();
  const { control } = server;
  server.control = { kind: 'failed' };
  const unreached = { names: [], line: 'No files: the server could not be reached.', waits: false };
  assert.deepEqual(await look(FIRST, '', true), unreached);
  server.control = control;
  seen.at = 10_000;
  assert.deepEqual(await look(FIRST, 'a', true), unreached);
  seen.at = 10_001;
  assert.deepEqual(await look(FIRST, 'as'), LOOKING);
  assert.equal(seen.reads, 2);
});

test('nothing is asked while nobody sees the page, and what was given up then is asked anew', async () => {
  const { look, answers, sent, seen } = await desk();
  seen.hidden = true;
  await look(FIRST, '', true);
  assert.deepEqual([seen.reads, sent.length], [0, 0]);
  seen.hidden = false;
  await look(FIRST, '');
  seen.hidden = true;
  await answers({ kind: 'ok', value: null });
  await look(FIRST, '');
  assert.equal(sent.length, 1);
  seen.hidden = false;
  assert.deepEqual(await look(FIRST, ''), LOOKING);
  assert.equal(sent.length, 2);
});

test('a session that ended is told, whichever request finds it', async () => {
  const { look, answers, server, seen } = await desk();
  await look(FIRST, '', true);
  await answers({ kind: 'signed-out' });
  assert.equal(seen.signedOut, 1);
  server.control = { kind: 'signed-out' };
  seen.at = 10_001;
  await look(FIRST, '', true);
  assert.equal(seen.signedOut, 2);
});

test('what a machine named is read, and another shape is refused where it differs', () => {
  assert.equal(parseNamed({ answer: null }), null);
  assert.deepEqual(parseNamed({ answer: { files: { names: ['docs/a b.md'], whole: false } } }), { names: ['docs/a b.md'], whole: false });
  /** @type {[unknown, string][]} */
  const broken = [
    [{ answer: { trees: {} } }, '$.answer.files'],
    [{ answer: { files: { names: ['a', 7], whole: true } } }, '$.answer.files.names[1]'],
    [{ answer: { files: { names: [] } } }, '$.answer.files.whole'],
  ];
  for (const [body, path] of broken) {
    assert.throws(() => parseNamed(body), (error) => error instanceof ContractError && error.path === path, path);
  }
});
