// @ts-check
/**
 * What keeps the runs of a machine from opening their pull requests, in words, and what changes it. Pure.
 */

import { withSignsShown } from './hidden-signs.js';
import { tr } from './translate.js';

/** A command to run on a machine, and the words that say where. @typedef {{ words: string, command: string }} Remedy */

/**
 * What a machine that cannot open pull requests lacks: said beside its name, or `of` it by its name with the
 * words of the remedy, or in a list of its runs, and what changes it.
 * @type {Readonly<Record<import('./kanban-control.js').Lack, { says: string, of: (host: string) => string, ofRuns: (host: string) => string, remedy: Remedy }>>}
 */
export const LACKING = Object.freeze({
  forge_tool: {
    says: tr('There gh is not installed, so a run could not open its pull request.'),
    of: (host) => tr('{host} listens, but gh is not installed. Install the GitHub CLI there, then run:', { host }),
    ofRuns: (host) => tr('On {host} gh is not installed, so no run with a pull request is named.', { host }),
    remedy: { words: tr('Install the GitHub CLI there, then run:'), command: 'gh auth login' },
  },
  forge_sign_in: {
    says: tr('There gh is not signed in, so a run could not open its pull request.'),
    of: (host) => tr('{host} listens, but gh is not signed in. Sign it in there:', { host }),
    ofRuns: (host) => tr('On {host} gh is not signed in, so no run with a pull request is named.', { host }),
    remedy: { words: tr('Sign it in there:'), command: 'gh auth login' },
  },
});

/**
 * What a machine lacks to open the pull request of a run, and what changes it; `null` when it lacks
 * nothing.
 * @param {Pick<import('./kanban-control.js').Machine, 'lacks'>} machine
 */
export const lackOf = ({ lacks: [lack] }) => (lack === undefined ? null : LACKING[lack]);

/**
 * Why a machine may have a run that is not among those it named for another to begin from. One that named not
 * even a branch looked at nothing, and says why where it tells of the pull requests.
 * @param {Pick<import('./kanban-starts.js').Starts, 'pulls' | 'branches' | 'allBranches'>} told
 * @param {Pick<import('./kanban-control.js').Machine, 'lacks' | 'host'>} machine
 */
export const whyNotEveryRun = ({ pulls: { why }, branches, allBranches }, machine) => (why !== null && branches.length === 0 && !allBranches
  ? withSignsShown(why)
  : lackOf(machine)?.ofRuns(machine.host) ?? tr('Not every run is here.'));
