// @ts-check
/** What a branch changes as the server tells it, for the tests of the section that shows it. */

export const HEAD = 'c0de'.repeat(10);
export const BASE = '4ead'.repeat(10);

/** A place in the repository of the branch. @param {string} path @param {number} line */
export const spot = (path, line) => ({
  repository: null, path, line, link: { href: `https://github.com/acme/widgets/blob/${HEAD}/${path}#L${line}`, outside: true },
});

/**
 * A use of one definition by another, by their numbers.
 * @param {number} from
 * @param {number} to
 * @param {Record<string, unknown>} [over]
 */
export const use = (from, to, over = {}) => ({
  from,
  to,
  side: 'after',
  broken: false,
  relation: 'calls',
  words: 'calls',
  confidence: 'proven',
  distance: 1,
  spot: spot('src/bill.rs', 4),
  grounds: [{ kind: 'declared', steps: [{ words: 'imported', name: 'total', spot: spot('src/bill.rs', 1) }] }],
  ...over,
});

/** The branch `alice/1-rates`, compared: the function `total` has another signature. @param {Record<string, unknown>} [over] */
export const compared = (over = {}) => ({
  revision: HEAD,
  base: BASE,
  repositories: ['api'],
  definitions: ['total', 'bill', 'checkout', 'adds_up'].map((name) => ({ name, test: name === 'adds_up', type: false })),
  changes: [{ words: 'signature changed', name: 'total', spot: spot('src/total.rs', 3), definitions: [0] }],
  uses: [],
  tests: [],
  gaps: [],
  gaps_left_out: 0,
  goes_on: false,
  restricted: false,
  others: { items: [], left_out: 0, not_compared: 0 },
  ...over,
});

/** The answer for an item with one branch. @param {unknown} told @param {readonly unknown[]} [revisions] */
export const answer = (told, revisions = [{ revision: HEAD, base: BASE, current: true }]) => ({
  told: {
    gone: [],
    branches: [{
      repository: 'api',
      branch: { label: 'alice/1-rates', main: { href: 'https://github.com/acme/widgets/tree/alice/1-rates', outside: true } },
      revisions,
      told,
    }],
  },
});
