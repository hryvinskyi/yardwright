// @ts-check
/**
 * The code of a small made-up repository, published on a running server as a member publishes it: by `yw`
 * in a checkout. `main` is published, and two revisions of the branch `alice/1-rates`, on which alice works
 * in the seeded project. The first revision changes how a total is rounded, the second one also how a rate
 * is applied.
 */

import { execFile } from 'node:child_process';
import { existsSync } from 'node:fs';
import { appendFile, mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { devNull, tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { promisify } from 'node:util';

import { serverBinary } from './fixtures.js';
import { PROJECT } from './server-process.js';

const run = promisify(execFile);

const BRANCH = 'alice/1-rates';

/** The files that no revision changes. */
const FILES = Object.freeze({
  'Cargo.toml': '[package]\nname = "widgets"\nversion = "0.1.0"\nedition = "2024"\n',
  'src/lib.rs': 'pub mod billing;\npub mod checkout;\n',
  'src/billing.rs': 'pub mod rates;\npub mod round;\n',
  'src/checkout.rs': `use crate::billing::rates::Rate;
use crate::billing::round::round;

/// What a customer pays.
pub fn total(prices: &[i64]) -> i64 {
    let sum = prices.iter().sum();
    round(sum, 5)
}

/// The line under the prices.
pub fn receipt(prices: &[i64]) -> i64 {
    total(prices)
}

/// The least that any of the rates makes of a price.
pub fn least(rates: Vec<Rate>, price: i64) -> i64 {
    let mut least = price;
    for rate in rates {
        least = least.min(rate.apply(price));
    }
    least
}
`,
});

/** Rounding by this expression, and its test. @param {string} sum */
const rounding = (sum) => `/// Rounds a sum to a step.
pub fn round(sum: i64, step: i64) -> i64 {
    ${sum}
}

#[cfg(test)]
mod tests {
    use super::round;

    #[test]
    fn a_whole_step_stays() {
        let rounded = round(15, 5);
        assert!(rounded == 15);
    }
}
`;

/** A rate that is applied by this expression. @param {string} price */
const rate = (price) => `/// A part of a price in percent.
pub struct Rate {
    pub percent: i64,
}

impl Rate {
    pub fn apply(&self, price: i64) -> i64 {
        ${price}
    }
}
`;

/** The built command line, which stands beside the server. @returns {string} */
function commandLine() {
  const binary = join(dirname(serverBinary()), process.platform === 'win32' ? 'yw.exe' : 'yw');
  if (!existsSync(binary)) {
    throw new Error(`${binary} is missing; build it with: cargo build -p yw`);
  }
  return binary;
}

/**
 * The full names of the published commits.
 * @typedef {{ main: string, first: string, second: string }} Published
 */

/**
 * Publishes the code as alice.
 * @param {import('./server-process.js').RunningServer} yw
 * @returns {Promise<Published>}
 */
export async function publishCode(yw) {
  const home = await mkdtemp(join(tmpdir(), 'yw-e2e-code-'));
  const checkout = join(home, 'widgets');
  const when = '2026-03-01T12:00:00Z';
  // Nothing of the person who runs the tests reaches Git or the command line.
  const env = {
    PATH: process.env.PATH,
    SystemRoot: process.env.SystemRoot,
    HOME: home,
    USERPROFILE: home,
    GIT_CONFIG_GLOBAL: devNull,
    GIT_CONFIG_NOSYSTEM: '1',
    GIT_AUTHOR_NAME: 'Alice Example',
    GIT_AUTHOR_EMAIL: 'alice@example.com',
    GIT_AUTHOR_DATE: when,
    GIT_COMMITTER_NAME: 'Alice Example',
    GIT_COMMITTER_EMAIL: 'alice@example.com',
    GIT_COMMITTER_DATE: when,
    YW_CONFIG_DIR: join(home, 'config'),
    YW_STATE_DIR: join(home, 'state'),
    YW_TOKEN: yw.adminToken,
  };
  /** @param {readonly string[]} args */
  const git = async (...args) => (await run('git', args, { cwd: checkout, env })).stdout.trim();

  /**
   * Commits these files and publishes the commit on a branch.
   * @param {string} branch
   * @param {Readonly<Record<string, string>>} files
   * @returns {Promise<string>} the commit's name
   */
  const publish = async (branch, files) => {
    for (const [path, text] of Object.entries(files)) {
      await mkdir(dirname(join(checkout, path)), { recursive: true });
      await writeFile(join(checkout, path), text);
    }
    await git('add', '-A');
    await git('commit', '-q', '-m', `Work on ${branch}`);
    await run(commandLine(), ['code', 'publish', '--target', branch], { cwd: checkout, env });
    return git('rev-parse', 'HEAD');
  };

  try {
    await mkdir(checkout);
    await git('init', '-q', '-b', 'main');
    await git('remote', 'add', 'origin', 'https://github.com/acme/widgets');
    // The server's address is another one each time, and the commits are the same.
    await writeFile(join(checkout, '.yw.toml'), `server = "${yw.url}"\nproject = "${PROJECT}"\nrepo = "api"\n`);
    await appendFile(join(checkout, '.git', 'info', 'exclude'), '.yw.toml\n');
    const main = await publish('main', {
      ...FILES,
      'src/billing/round.rs': rounding('sum / step * step'),
      'src/billing/rates.rs': rate('price * self.percent / 100'),
    });
    await git('switch', '-q', '-c', BRANCH);
    const first = await publish(BRANCH, { 'src/billing/round.rs': rounding('(sum + step / 2) / step * step') });
    const second = await publish(BRANCH, { 'src/billing/rates.rs': rate('(price * self.percent + 99) / 100') });
    return { main, first, second };
  } finally {
    await rm(home, { recursive: true, force: true });
  }
}
