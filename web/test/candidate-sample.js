// @ts-check
/** What a machine says of its candidates, as the tests of the page hold it. */

/** @typedef {import('../src/candidate-answers.js').Here} Here */
/** @typedef {Extract<import('../src/candidate-answers.js').Kept, { kind: 'read' }>} Read */
/** @typedef {import('../src/candidate-answers.js').Process} Process */
/** @typedef {import('../src/candidate-scenarios.js').Scenario} Scenario */
/** @typedef {import('../src/candidate-report.js').CandidateReport} CandidateReport */
/** @typedef {Extract<import('../src/candidate-report.js').Verdict, { kind: 'broken' }>} Broken */

/** A candidate by the digit that its name consists of. @param {string} digit */
export const candidateOf = (digit) => digit.repeat(64);

export const C = candidateOf('c');

/** The place of the records. */
export const PLACE = '0123456789abcdef01234567';

/** @param {Partial<Read>} [over] @returns {Read} */
export const kept = (over = {}) => ({
  kind: 'read',
  candidate: C,
  name: 'release',
  recipient: 'production',
  beganAt: new Date('2026-03-02T09:00:00Z'),
  standing: 'passed',
  trials: 3,
  mostTrials: 25,
  mayBeProposed: true,
  ...over,
});

/** @param {Partial<Process>} [over] @returns {Process} */
export const process = (over = {}) => ({
  key: 'check-1', kind: 'check', candidate: C, proposal: null, beganAt: new Date('2026-03-02T09:20:00Z'), state: { kind: 'runs' }, ...over,
});

/** A way to make a candidate, whose changes the person names. @param {Partial<Scenario>} [over] @returns {Scenario} */
export const scenario = (over = {}) => ({
  name: 'release', base: { is: 'ref', name: 'origin/main' }, recipient: 'production', listsChanges: false, checks: { first: ['test'], more: 0 },
  trials: 25, minutes: 120, publication: 'browser',
  lacks: { changes: { first: [], more: 0 }, checks: { first: [], more: 0 }, publication: { first: [], more: 0 } }, ...over,
});

/** @param {Partial<Here>} [over] @returns {Here} */
export const here = (over = {}) => ({
  place: PLACE, scenarios: { is: 'told', first: [scenario()], more: 0 }, kept: [], hasMore: false, processes: [], isBusyInTerminal: false, ...over,
});

/** @param {string} name @param {Partial<import('../src/candidate-report.js').Change>} [over] */
const change = (name, over = {}) => ({ name, revision: '3'.repeat(40), title: `The ${name}`, item: null, ...over });

/** What was found of the two changes of the report below. @param {Partial<Broken>} [over] @returns {Broken} */
export const broken = (over = {}) => ({
  kind: 'broken',
  failure: { kind: 'step', step: 'test', hasStarted: true },
  alsoFailed: { first: [], more: 0 },
  changes: [0, 1],
  needed: [],
  comesBack: true,
  unproven: { first: [], more: 0 },
  without: { first: [[0], [1]], more: 0 },
  stopped: null,
  ...over,
});

/** @param {Partial<CandidateReport>} [over] @returns {CandidateReport} */
export const report = (over = {}) => ({
  candidate: C,
  name: 'release',
  recipient: 'production',
  base: { name: 'origin/main', commit: '1'.repeat(40) },
  commit: null,
  changes: [change('totals', { item: 'gh:acme/widgets#42' }), change('taxes'), change('rates')],
  needs: { first: [], more: 0 },
  blockers: 'all',
  inBase: { first: [], more: 0 },
  leftOut: { first: [], more: 0 },
  checkedBy: { first: ['test'], more: 0 },
  machine: { name: 'bob-mac', system: 'macos aarch64', git: 'git version 2.53.0' },
  triedAt: new Date('2026-03-02T09:10:00Z'),
  trials: [],
  earlierTrials: 0,
  verdict: broken(),
  printed: [],
  reproduce: [],
  mayGoOn: false,
  hasItems: true,
  ...over,
});
