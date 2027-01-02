// @ts-check
/**
 * A machine that listens for its member while a case runs and says what it has of candidates. A case says what
 * there is and what comes of everything else that is asked, and changes it as it goes.
 */

import { answerSetupAsk, hearAll } from './machine-api.js';
import { CHECKOUT, keepsAsking } from './run-machine.js';
import { startsSaid } from './starts-machine.js';

/** The machine as it names itself. */
export const MACHINE = Object.freeze({ id: '00000000000000000000000000000b0b', host: 'bob-mac' });

const NONE = Object.freeze({ first: [], more: 0 });

/** A candidate by the digit that its name consists of. @param {string} digit */
export const candidateOf = (digit) => digit.repeat(64);

/** A time so many minutes ago. @param {number} minutes */
const ago = (minutes) => new Date(Date.now() - minutes * 60_000).toISOString();

/** A candidate that is kept there. @param {string} digit @param {Record<string, unknown>} [over] */
export const kept = (digit, over = {}) => ({
  kind: 'read', candidate: candidateOf(digit), name: 'release', recipient: 'production', began_at: ago(60), standing: 'passed', trials: 3,
  most_trials: 25, may_be_proposed: true, ...over,
});

/** Something that was begun there and is at work. @param {string} key @param {string} kind @param {string | null} digit @param {Record<string, unknown>} [over] */
export const process = (key, kind, digit, over = {}) => ({
  key, kind, candidate: digit === null ? null : candidateOf(digit), proposal: null, began_at: ago(1), state: { kind: 'runs' }, ...over,
});

/** A way to make a candidate, whose changes the person names. @param {string} name @param {Record<string, unknown>} [over] */
export const scenario = (name, over = {}) => ({
  name, base: { ref: 'origin/main' }, recipient: 'production', lists_changes: false, checks: { first: ['build', 'tests'], more: 0 }, trials: 25, minutes: 120,
  publication: 'browser', lacks: { changes: NONE, checks: NONE, publication: NONE }, ...over,
});

/** What is there. @param {Record<string, unknown>} [over] */
export const here = (over = {}) => ({
  place: '0123456789abcdef01234567', scenarios: { told: NONE }, kept: [], has_more: false, processes: [], is_busy_in_terminal: false, ...over,
});

/** What came of a candidate that two of its three changes break together. @param {string} digit @param {Record<string, unknown>} [over] */
export const report = (digit, over = {}) => ({
  candidate: candidateOf(digit),
  name: 'release',
  recipient: 'production',
  base: { name: 'origin/main', commit: '1'.repeat(40) },
  commit: null,
  changes: [
    { name: 'totals', revision: '3'.repeat(40), title: 'Round the totals', item: 'gh:acme/widgets#42', adds: 2 },
    { name: 'taxes', revision: '4'.repeat(40), title: 'Read the taxes once', item: null, adds: 1 },
    { name: 'rates', revision: '5'.repeat(40), title: 'Ask for the rates', item: null, adds: 1 },
  ],
  needs: { first: [{ change: 2, needs: 1, known_from: 'it holds its commits' }], more: 0 },
  blockers: 'all',
  in_base: NONE,
  left_out: NONE,
  prepared_by: { first: ['install'], more: 0 },
  checked_by: { first: ['tests'], more: 0 },
  most_trials: 25,
  minutes: 120,
  machine: { name: MACHINE.host, system: 'macos aarch64', git: 'git version 2.53.0' },
  began_at: ago(60),
  tried_at: ago(50),
  trials: [
    { number: 1, purpose: 'whole', changes: [0, 1, 2], in_used_tree: false, seconds: 95, outcome: { kind: 'failed', step: 'tests', how: 'exit status 1', others: 0 } },
    { number: 2, purpose: 'base', changes: [], in_used_tree: true, seconds: 80, outcome: { kind: 'passed' } },
  ],
  earlier_trials: 0,
  verdict: {
    kind: 'broken', failure: { kind: 'step', step: 'tests', has_started: true }, also_failed: NONE, changes: [0, 1], needed: [], comes_back: true,
    unproven: NONE, without: { first: [[0], [1, 2]], more: 0 }, stopped: null,
  },
  printed: [{ trial: 1, step: 'tests', how: 'exit status 1', tail: Array.from({ length: 40 }, (_, at) => `line ${at + 1} of the tests`).join('\n'), is_cut: true, file: '/home/bob/trials/1-tests.log' }],
  reproduce: [`git checkout --detach ${'1'.repeat(40)}`, `git merge --no-edit ${'3'.repeat(40)}`, `git merge --no-edit ${'4'.repeat(40)}`],
  may_go_on: false,
  has_items: true,
  ...over,
});

/** @typedef {Record<string, unknown> & { do: string, key?: string, candidate?: string }} Want */

/**
 * @typedef {object} CandidatesMachine
 * @property {Record<string, unknown>} says what it says of itself when it asks what is wanted
 * @property {Record<string, unknown>} here
 * @property {Map<string, Record<string, unknown>>} reports by the candidate
 * @property {(want: Want) => unknown} answer what comes of anything but a look and a report; `undefined` for nothing
 * @property {import('./starts-machine.js').Pull[]} pulls those that are open there
 * @property {Want[]} asked what was asked but for looks and reports, in order
 * @property {() => Promise<void>} stop
 */

/**
 * Has a machine listen until it is stopped.
 * @param {string} baseUrl
 * @param {string} token the member's token
 * @param {{ checkout?: string, machine?: import('./machine-api.js').Machine }} [where]
 * @returns {Promise<CandidatesMachine>}
 */
export async function keepingCandidates(baseUrl, token, { checkout = CHECKOUT, machine: as = MACHINE } = {}) {
  /** @type {CandidatesMachine} */
  const machine = {
    says: { repository: 'widgets', keeps_candidates: true, begins_from: true },
    here: here(),
    reports: new Map(),
    answer: () => 'began',
    pulls: [],
    asked: [],
    stop: async () => stop(),
  };
  /** The server tells of a question until its answer is there. @type {Set<number>} */
  const heard = new Set();
  const stop = await keepsAsking(async () => {
    const { setupAsks } = await hearAll(baseUrl, token, checkout, as, machine.says);
    for (const ask of setupAsks) {
      if ((ask.want !== 'candidates' && ask.want !== 'starts') || heard.has(ask.id)) {
        continue;
      }
      heard.add(ask.id);
      if (ask.want === 'starts') {
        const has = { pulls: machine.pulls, rest: 'nothing', unread: null, runs: [], allRuns: true };
        await answerSetupAsk(baseUrl, token, checkout, ask.id, { starts: startsSaid(has, ask.search ?? '') });
        continue;
      }
      const { candidates: want } = ask;
      if (want.do === 'look') {
        await answerSetupAsk(baseUrl, token, checkout, ask.id, { candidates: { here: machine.here } });
      } else if (want.do === 'report') {
        const told = machine.reports.get(want.candidate ?? '');
        await answerSetupAsk(baseUrl, token, checkout, ask.id, { candidates: told === undefined ? { refused: 'no_record' } : { report: told } });
      } else {
        machine.asked.push(want);
        const answer = machine.answer(want);
        if (answer !== undefined) {
          await answerSetupAsk(baseUrl, token, checkout, ask.id, { candidates: answer });
        }
      }
    }
  });
  return machine;
}
