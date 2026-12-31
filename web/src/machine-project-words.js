// @ts-check
/** What the form of a project calls things: its parts, who says a command, what was left aside, and why something cannot be so. Pure. */

import { withSignsShown } from './hidden-signs.js';
import { isOpen } from './machine-project-form.js';
import { faultSaid } from './machine-commands-words.js';
import { tr, trCount, trList } from './translate.js';

/** @typedef {import('./machine-project.js').Component} Component */
/** @typedef {import('./machine-project.js').LeftAside} LeftAside */
/** @typedef {import('./machine-project.js').NewBase} NewBase */
/** @typedef {import('./machine-project.js').Proposal} Proposal */
/** @typedef {import('./machine-project.js').Standing} Standing */

/** A folder of the project. @param {string} root */
export const folderSaid = (root) => (root === '' ? tr('the top') : withSignsShown(root));

/** What is told of a component beside its folder. @param {Component} component */
export const componentSaid = ({ kind, file, packages, documents, isKnown }) => [
  documents === null ? kind : tr('documents'),
  file === null ? null : withSignsShown(file),
  documents === null ? null : trCount('1 file', '{count} files', documents),
  packages === 0 ? null : trCount('1 package below', '{count} packages below', packages),
  isKnown ? null : tr('yw does not know how it is judged'),
].filter((said) => said !== null).join(' · ');

/** Where the project says a command. @param {Proposal} proposal */
export const saidBy = ({ kind, saidBy: sources, isUsual }) => {
  const files = sources.map(({ file, line }) => `${withSignsShown(file)}${line === null ? '' : `:${line}`}`).join(', ');
  return isUsual ? tr('Usual for {kind}: {files}', { kind, files }) : files;
};

/** How a script behind a command begins. @param {{ text: string, more: number }} script */
export const scriptSaid = ({ text, more }) => {
  const begins = tr('Runs: {text}', { text: withSignsShown(text) });
  return more === 0 ? begins : `${begins} ${trCount('… and 1 more character', '… and {count} more characters', more)}`;
};

/** What the machine does not have of what a proposal starts. @param {Proposal} proposal */
export const missingIn = ({ commands }) => [...new Set(commands.flatMap(({ missing }) => missing ?? []))]
  .map((program) => tr('{program} is not installed there.', { program: withSignsShown(program) }));

/** What contradicts itself in the project. @param {import('./machine-project.js').Standing['questions'][number]} question */
export const questionSaid = ({ root, kind, files }) => tr('{folder} ({kind}): {files} contradict each other', {
  folder: folderSaid(root), kind, files: trList(files.map(withSignsShown)),
});

/** What the look left aside, a line for each. @param {LeftAside} left @returns {readonly string[]} */
export const leftSaid = ({ files, workflows, unfit, packages, components, proposals, unnamed, repositories, uncovered, untold }) => [
  // The machine says why in English alone.
  ...files.map(({ file, why }) => `${withSignsShown(file)}: ${withSignsShown(why)}`),
  ...workflows.map(({ file, commands }) => trCount('{file}: 1 command that yw does not know', '{file}: {count} commands that yw does not know', commands, { file: withSignsShown(file) })),
  ...uncovered.map(({ extension, files: many }) => trCount('1 file *.{extension}, of no part that yw knows', '{count} files *.{extension}, of no part that yw knows', many, { extension: withSignsShown(extension) })),
  ...repositories.map((folder) => tr('{folder}: another repository', { folder: withSignsShown(folder) })),
  unfit === 0 ? null : trCount('1 command that is too long, or cannot be shown as it is written', '{count} commands that are too long, or cannot be shown as they are written', unfit),
  packages === 0 ? null : trCount('1 package in folders of others’ code, samples and built files', '{count} packages in folders of others’ code, samples and built files', packages),
  components === 0 ? null : trCount('1 more part of the project', '{count} more parts of the project', components),
  proposals === 0 ? null : trCount('1 more command', '{count} more commands', proposals),
  unnamed === 0 ? null : trCount('1 file that was not looked at, or whose name is no text', '{count} files that were not looked at, or whose names are no text', unnamed),
  untold === 0 ? null : trCount('1 more line that found no room here', '{count} more lines that found no room here', untold),
].filter((said) => said !== null);

/** Why the command of a proposal cannot be so. @param {Proposal} proposal @param {string} place @param {import('./machine-commands.js').Fault} fault */
export const commandFault = (proposal, place, fault) => {
  if (fault !== 'empty') {
    return faultSaid(proposal.part, place, fault);
  }
  return isOpen(proposal) ? tr('Pick one of the commands, or write one.') : tr('Write a command, or take the tick away.');
};

/** Why the machine takes nothing of what was chosen, where no row says it. @type {Readonly<Record<Exclude<import('./machine-project.js').ChoiceFault['is'], 'row'>, string>>} */
export const CHOICE_FAULTS = Object.freeze({
  no_check: tr('A run needs one check at least.'),
  unknown: tr('The project does not propose this any more.'),
  open: tr('Pick one of the commands, or write one.'),
  is_there: tr('This stands in the settings already.'),
  name_taken: tr('Another check has the same name.'),
});

/** Why no branch is known that work begins from. */
const WHY_UNSAID = Object.freeze(/** @type {const} */ ({
  not_shown: (/** @type {string} */ remote) => tr('The first branch of {remote} has a name that cannot be shown as it is.', { remote }),
  unknown: (/** @type {string} */ remote) => tr('This clone does not say which branch of {remote} is the first one.', { remote }),
  any_of: (/** @type {string} */ remotes) => tr('None of the remotes {remotes} is called origin.', { remotes }),
  no_remote: () => tr('The repository has no remote, and a run that changes code needs one.'),
}));

/** What is told of the base of new settings, and the line that somebody has to write before a run can begin. @param {NewBase} base @returns {{ says: string, write: string | null }} */
export const baseSaid = (base) => {
  if (base.is === 'named') {
    return { says: tr('Runs will begin from {base}.', { base: withSignsShown(base.branch) }), write: null };
  }
  const { why, remotes, begins } = base;
  const reason = WHY_UNSAID[why](remotes.map((remote) => withSignsShown(remote)).join(', '));
  if (begins !== null) {
    return { says: `${reason} ${tr('Runs will begin from {base}, if the remote has that branch. For another one, save this and press “Change…”.', { base: withSignsShown(begins) })}`, write: null };
  }
  const [only, ...others] = remotes;
  const remote = only === undefined ? '' : `${others.length === 0 ? only : '<remote>'}/`;
  return {
    says: `${reason} ${tr('No run can begin until .git/yw/run.toml names the branch. Save this first, then write there, under [run]:')}`,
    write: `base = "${remote}<branch>"`,
  };
};

/** What is said once something of a project was saved, and the line that is missing still. @param {Pick<Standing, 'hasSettings' | 'base'>} before how it stood before @returns {{ says: string, write: string | null }} */
export const savedSaid = ({ hasSettings, base }) => {
  const write = hasSettings || base === null ? null : baseSaid(base).write;
  const says = write === null
    ? tr('Saved. The runs that begin next use what .git/yw/run.toml says now.')
    : tr('Saved. No run can begin until .git/yw/run.toml names the branch. Write there, under [run]:');
  return { says, write };
};
