// @ts-check
/**
 * What a person sends when yw itself does something wrong. The text names the releases and the browser, and
 * nothing of the project, its people or where the server is: they read it first, and say the rest where the
 * report is taken.
 */

/** Where the makers of yw take reports. */
const ISSUES = 'https://github.com/hryvinskyi/yardwright/issues/new';

/**
 * @typedef {object} ProblemReport
 * @property {string} text
 * @property {'makers' | 'operator'} taker who takes it: the makers of yw, or whoever runs this server
 * @property {string} address the page where they do
 */

/**
 * @param {object} about
 * @param {string} about.release the release of yw the server is
 * @param {string} about.browser what the browser says it is
 * @param {string | undefined} about.support where the operator takes reports, when they do
 * @param {readonly string[]} about.versions of yw on the machines of the person that listen
 * @returns {ProblemReport}
 */
export function problemReport({ release, browser, support, versions }) {
  const text = [
    'What I did:',
    '',
    'What happened:',
    '',
    'What I expected:',
    '',
    `Server: yw ${release}`,
    `Browser: ${browser}`,
    versions.length === 0
      ? 'yw on my computer (what `yw --version` says), when a run or the terminal is part of it:'
      : `yw on my computers: ${[...new Set(versions)].sort().join(', ')}`,
  ].join('\n');
  return support === undefined
    ? { text, taker: 'makers', address: `${ISSUES}?${new URLSearchParams({ body: text })}` }
    : { text, taker: 'operator', address: support };
}
