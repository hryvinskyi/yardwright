// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { choosing, groupsOf, parseImpact } from '../src/kanban-impact.js';
import { evidenceOf, scopeOf, sharedWords, spotText, summaryOf, testWords, userOf } from '../src/kanban-impact-words.js';
import { ContractError } from '../src/shape.js';
import { BASE, HEAD, answer, compared, spot, use } from './kanban-impact-sample.js';

/** What the page makes of one branch that was compared. @param {Record<string, unknown>} [over] */
function read(over) {
  const impact = parseImpact(answer({ compared: compared(over) }));
  const told = impact.state === 'told' ? impact.branches[0]?.told : undefined;
  if (told?.state !== 'compared') {
    throw new Error('nothing was compared');
  }
  return told;
}

/** @param {readonly import('../src/kanban-impact.js').Reached[]} reached @param {import('../src/kanban-impact.js').Compared} told */
const names = (reached, told) => reached.map(({ who, through }) => [told.definitions[who]?.name, ...through].join(' < '));

test('only a use that the server calls proven stands among the proven ones', () => {
  const words = ['proven', 'observed', 'possible', 'very_likely'];
  const told = read({ uses: words.map((confidence, at) => use(1, 0, { confidence, spot: spot('src/bill.rs', at + 1) })) });
  const [group] = groupsOf(told);
  assert.deepEqual(group?.proven.map(({ use: { confidence } }) => confidence), ['proven']);
  assert.deepEqual(group?.possible.map(({ use: { confidence } }) => confidence), ['observed', 'possible', 'very_likely']);
  assert.equal(summaryOf(told, 'api'), '1 definition changed · 4 places use what changed, 3 unproven');
});

test('a use stands under each change it leads to, with the definitions on the way', () => {
  const changes = [
    { words: 'signature changed', name: 'total', definitions: [0] },
    { words: 'body changed', name: 'bill', definitions: [1] },
  ];
  // adds_up uses checkout, which uses bill, which uses total. The server tells each use once.
  const told = read({ changes, uses: [use(1, 0), use(2, 1), use(3, 2, { distance: 2 })] });
  assert.deepEqual(groupsOf(told).map(({ proven }) => names(proven, told)), [
    ['bill', 'checkout < bill', 'adds_up < checkout < bill'],
    ['checkout', 'adds_up < checkout'],
  ]);
  assert.equal(summaryOf(told, 'api'), '2 definitions changed · 3 places use what changed, 1 through others');
});

test('who calls a contract is led to what fulfils it, and who uses a type not to what the type holds', () => {
  const promised = { relation: 'implements', words: 'implements' };
  const holds = { relation: 'defines', words: 'defines' };
  const calls = [use(0, 1, promised), use(2, 1, { distance: 2 })];
  const definitions = [{ name: 'Bill::total', test: false, type: false }, { name: 'Sum::total', test: false, type: false }, { name: 'checkout', test: false, type: false }];
  const through = read({ definitions, uses: calls });
  assert.deepEqual(groupsOf(through).map(({ change, proven }) => [change?.name, names(proven, through)]), [['total', ['Sum::total', 'checkout < Sum::total']]]);
  const ofType = read({ uses: [use(1, 0, holds), use(2, 1, { distance: 2 })] });
  assert.deepEqual(groupsOf(ofType).map(({ change, proven }) => [change?.name, names(proven, ofType)]), [['total', ['bill']], [undefined, ['checkout']]]);
});

test('uses and tests that lead to none of the changes told are not lost', () => {
  const told = read({
    uses: [use(1, 0), use(2, 3)],
    tests: [{ of: 0, name: 'adds_up', seen: false, results: [] }, { of: 2, name: 'pays', seen: true, results: ['passed'] }],
  });
  const [first, apart, ...more] = groupsOf(told);
  assert.deepEqual([first?.tests.map(({ name }) => name), apart?.change, apart?.tests.map(({ name }) => name), more], [['adds_up'], null, ['pays'], []]);
  assert.deepEqual(apart === undefined ? [] : names(apart.proven, told), ['checkout']);
});

/** What keeps an empty list from being a "no". @type {[string, Record<string, unknown>][]} */
const LIMITS = [
  ['a gap', { gaps: [{ words: 'the name is computed at run time', detail: null, spot: null }] }],
  ['gaps that are only counted', { gaps_left_out: 2 }],
  ['a limit', { stopped: 'the limit of time' }],
  ['a next part', { goes_on: true }],
  ['a closed repository', { restricted: true }],
];

test('that nothing uses a change, or nothing changed, is said only when nothing was left out', () => {
  assert.equal(summaryOf(read(), 'api'), '1 definition changed · nothing in api uses what changed');
  assert.equal(summaryOf(read({ changes: [] }), 'api'), 'No definition in api is other than at 4ead4ead.');
  for (const [what, limit] of LIMITS) {
    assert.match(summaryOf(read(limit), 'api'), /it is not known whether anything uses what changed/, what);
    assert.match(summaryOf(read({ changes: [], ...limit }), 'api'), /^It is not known whether anything in api is other/, what);
  }
});

test('what is said names each repository that was looked at', () => {
  const alone = read();
  assert.equal(scopeOf(alone, 'api'), 'Looked at api.');
  const both = read({ repositories: ['api', 'web'] });
  assert.equal(scopeOf(both, 'api'), 'Looked at api and web.');
  assert.equal(summaryOf(both, 'api'), '1 definition changed · nothing in api or web uses what changed');
  assert.equal(scopeOf(read({ repositories: ['api', 'docs', 'web'] }), 'api'), 'Looked at api, docs and web.');
});

test('a use in another repository is named with it, and leads to its lines only where the server gives an address', () => {
  const page = { href: `https://github.com/acme/web/blob/${HEAD}/src/app.ts#L3`, outside: true };
  const place = { repository: 'web', path: 'src/app.ts', line: 3 };
  const uses = [use(1, 0, { side: 'before', spot: { ...place, link: page } }), use(2, 0, { side: 'before', spot: { ...place, link: null } })];
  const told = read({ repositories: ['api', 'web'], uses });
  assert.deepEqual(told.uses.map(({ spot: at }) => [spotText(at), at.link]), [['web:src/app.ts:3', page], ['web:src/app.ts:3', null]]);
  assert.equal(summaryOf(told, 'api'), '1 definition changed · 2 places use what changed');

  // Only the repository of the branch has a state before the change.
  assert.equal(scopeOf(told, 'api'), 'Looked at api and web.');
  const own = use(3, 0, { side: 'before' });
  assert.equal(scopeOf(read({ repositories: ['api', 'web'], uses: [...uses, own] }), 'api'), 'Looked at api and web. Uses in api are shown where they stood before the change.');
});

test('the sentence on top counts what is shown and says when there is more', () => {
  const changes = [
    { words: 'added', name: 'total', definitions: [0] },
    { words: 'dependency changed', name: null, detail: 'cargo serde: 1.0 → 1.1', definitions: [] },
  ];
  assert.equal(summaryOf(read({ changes, uses: [use(1, 0)], goes_on: true }), 'api'), '1 definition changed, 1 other change · 1 place uses what changed · there is more than is shown');
  assert.match(summaryOf(read({ uses: [use(1, 0)], stopped: 'the limit of depth' }), 'api'), / · there may be more than is shown$/);
});

/** What each evidence is said as. @type {[Record<string, unknown>, string][]} */
const EVIDENCE = [
  [{ kind: 'declared', steps: [{ words: 'imported', name: 'total', spot: spot('src/bill.rs', 1) }, { words: 'a member of the type', name: null, spot: spot('src/bill.rs', 2) }] }, 'imported (total), then a member of the type'],
  [{ kind: 'build', by: 'an-indexer 1.2' }, 'bound by a build (an-indexer 1.2)'],
  [{ kind: 'adapter', by: 'a-reader 3' }, 'answered by a program outside (a-reader 3)'],
  [{ kind: 'manifest', by: 'Cargo.toml' }, 'named in Cargo.toml'],
  [{ kind: 'interface', by: 'openapi.json' }, 'the same operation in two documents (openapi.json)'],
  [{ kind: 'coverage', by: 'adds_up' }, 'seen when adds_up ran'],
  [{ kind: 'name' }, 'only the name is the same'],
  [{ kind: 'dreamt' }, 'evidence that this page has no words for'],
];

test('each evidence is told in words, and one that the page does not know as such', () => {
  for (const [ground, words] of EVIDENCE) {
    const [told] = read({ uses: [use(1, 0, { grounds: [ground] })] }).uses;
    assert.equal(told && evidenceOf(told), words);
  }
  assert.equal(sharedWords('declaration'), 'changes the same file');
  assert.match(sharedWords('dreamt'), /no words for/);
});

test('code that stands in no definition is told as the file, and not by the sign that the answer has for it', () => {
  const { definitions } = read({ definitions: ['total', '<file>'].map((name) => ({ name, test: false, type: false })) });
  assert.deepEqual(definitions.map(userOf), [{ words: 'total', isName: true }, { words: 'the file', isName: false }]);
});

test('a use that is not proven says what is missing', () => {
  const guessed = { words: 'has this type', name: 'Bill', weak: 'inferred', spot: spot('src/cart.rs', 7) };
  /** @param {Record<string, unknown>} over */
  const said = (over) => read({ uses: [use(1, 0, over)] }).uses.map(evidenceOf)[0];
  assert.equal(said({ confidence: 'possible', grounds: [{ kind: 'declared', steps: [guessed] }] }), 'a type is only inferred at src/cart.rs:7: has this type (Bill)');
  assert.equal(said({ confidence: 'possible', grounds: [{ kind: 'name' }] }), 'not settled by the code: only the name is the same');
  assert.equal(said({ confidence: 'observed', grounds: [{ kind: 'coverage', by: 'adds_up' }] }), 'seen when it ran, not proven: seen when adds_up ran');
  assert.equal(said({ confidence: 'possible', grounds: [] }), 'not settled by the code: no evidence is told');
});

test('a test that nobody saw run what changed is not said to have run it', () => {
  const tests = [{ of: 0, name: 'adds_up', seen: false, results: [] }, { of: 0, name: 'pays', seen: true, results: ['failed'] }];
  assert.deepEqual(read({ tests }).tests.map(testWords), ['calls lead to it, and nothing shows that it ran it', 'ran it: failed']);
});

test('choosing a revision of one branch keeps what is shown of the others', () => {
  const older = 'beef'.repeat(10);
  const both = [{ revision: HEAD, base: BASE, current: true }, { revision: older, base: BASE, current: false }];
  const body = answer({ compared: compared() }, both);
  const other = answer({ compared: { ...compared(), revision: older } }, both).told.branches;
  const impact = parseImpact({ told: { gone: [], branches: [...body.told.branches, ...other] } });
  const branches = impact.state === 'told' ? impact.branches : [];
  const [first, second] = branches;
  if (first === undefined || second === undefined) {
    throw new Error('two branches are told');
  }
  assert.deepEqual(choosing(branches, first, older), [older, older]);
  assert.deepEqual(choosing(branches, second, HEAD), []);
});

test('an answer that names a definition it does not tell, or an address that is no web address, is refused', () => {
  const nowhere = { ...spot('src/bill.rs', 4), link: { href: 'javascript:alert(1)', outside: true } };
  for (const over of [{ uses: [use(1, 9)] }, { uses: [use(1, 0, { spot: nowhere })] }]) {
    assert.throws(() => read(over), ContractError);
  }
  assert.deepEqual(parseImpact('none'), { state: 'none' });
});
