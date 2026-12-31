// @ts-check
/**
 * What a machine found of the project in its checkout, as it tells it to whoever has its code: what the project
 * consists of, the commands that it proposes for the runs, how each stands to what they execute now, and what
 * was left aside. Parsed from what was opened. Pure.
 */

import { fault, inTheWay, place } from './machine-commands.js';
import { count, flag, list, nullable, oneOf, oneWay, record, text } from './shape.js';

/** @typedef {import('./machine-commands.js').Part} Part */

/**
 * A part of the project that is built and judged by itself: its folder, empty for the top; what it is one of;
 * the file that tells of it; how many packages it has below, or how many documents it is; and whether yw knows
 * how such a one is judged.
 * @typedef {{
 *   root: string,
 *   kind: string,
 *   file: string | null,
 *   packages: number,
 *   documents: number | null,
 *   isKnown: boolean,
 * }} Component
 */

/** A command line; `missing` is the program it starts, where the machine does not have it. @typedef {{ text: string, missing: string | null }} Command */

/**
 * How a proposal stands to the settings: nothing was said of it yet; it was decided against; its row runs it;
 * its row runs what the project said before; or what a person wrote.
 * @typedef {'new' | 'left_out' | 'there' | 'changed' | 'yours'} Stands
 */

/**
 * A command that the project proposes, and the row that it has or would have. `name` is what the project calls it,
 * which several can share. It has several commands while the project does not say which one it is. `runs` is how
 * the scripts behind it begin and how many characters are left out of each; `isUsual` is whether the kind of the
 * component says it and not the project itself; `now` is what its row runs; and `isMarked` whether it is taken when
 * nothing is said about it.
 * @typedef {{
 *   id: string,
 *   root: string,
 *   kind: string,
 *   name: string,
 *   commands: readonly Command[],
 *   runs: readonly { text: string, more: number }[],
 *   saidBy: readonly { file: string, line: number | null }[],
 *   isUsual: boolean,
 *   part: Part,
 *   row: string,
 *   stands: Stands,
 *   now: string | null,
 *   isMarked: boolean,
 * }} Proposal
 */

/**
 * What a look left aside: files that were not read and why; how many commands of each workflow yw does not know,
 * or cannot show; how many packages lie in folders of others' code; how much more there is than is named; the
 * folders of other repositories; and the files of no component, by the end of their names.
 * @typedef {{
 *   files: readonly { file: string, why: string }[],
 *   workflows: readonly { file: string, commands: number }[],
 *   unfit: number,
 *   packages: number,
 *   components: number,
 *   proposals: number,
 *   unnamed: number,
 *   repositories: readonly string[],
 *   uncovered: readonly { extension: string, files: number }[],
 *   untold: number,
 * }} LeftAside `untold` is how many entries of all these lists the answer had no room for
 */

/**
 * What new settings say of the branch that work begins from: this one; or none, why, of which remotes that is
 * told, and the branch that runs begin from all the same, `null` where none can begin.
 * @typedef {{ is: 'named', branch: string }
 *   | { is: 'unsaid', why: 'not_shown' | 'unknown' | 'any_of' | 'no_remote', remotes: readonly string[], begins: string | null }} NewBase
 */

/**
 * The project as it stands beside the settings of the runs, with what tells whether it still does, and the
 * changes the machine made last, by the key that the page gave to each. `base` is told of settings that would be
 * new, and `withoutRoom` is how many proposals would be marked in a part with more room.
 * @typedef {{
 *   folder: string,
 *   files: number,
 *   hasSettings: boolean,
 *   components: readonly Component[],
 *   proposals: readonly Proposal[],
 *   withoutRoom: number,
 *   notNamed: readonly { part: Part, row: string, command: string }[],
 *   questions: readonly { root: string, kind: string, files: readonly string[] }[],
 *   left: LeftAside,
 *   base: NewBase | null,
 *   digest: string,
 *   made: readonly string[],
 * }} Standing
 */

/**
 * Why nothing can be made of what a person took: a run needs a check; the project proposes nothing by that id,
 * does not say which command it is, or has it in the settings; another check has the name; or a part of the
 * settings, or the row with a name in it, cannot be so.
 * @typedef {{ is: 'no_check' }
 *   | { is: 'unknown' | 'open' | 'is_there', id: string }
 *   | { is: 'name_taken', name: string }
 *   | { is: 'row', name: string | null, place: import('./machine-commands.js').Place, why: import('./machine-commands.js').Fault }} ChoiceFault
 */

/**
 * Why the machine changed nothing: the project or the settings are others by now; what was taken cannot be so;
 * only the person at the machine can write such settings, with these rows; runs are in the way; the file is a
 * link; or it could not be written.
 * @typedef {{ is: 'changed', standing: Standing }
 *   | { is: 'choice', fault: ChoiceFault }
 *   | { is: 'by_hand', rows: string }
 *   | { is: 'runs_at_work', runs: readonly import('./machine-commands.js').RunInTheWay[] }
 *   | { is: 'linked' | 'not_written' }} Refusal
 */

/**
 * Why the machine shows nothing: its files were not known in time; the settings cannot be used, or the earlier
 * answers not read; the project is more than an answer holds; or it did not know what was asked.
 * @typedef {(typeof CLOSED)[number] | 'not_understood'} NotShown
 */

/** @typedef {{ kind: 'stands', standing: Standing } | { kind: 'closed', why: NotShown } | { kind: 'refused', refusal: Refusal }} ProjectAnswer */

const CLOSED = Object.freeze(/** @type {const} */ (['no_look', 'unusable', 'answers_unread', 'too_long']));

/** The parts that a project proposes rows for, and those that its settings can have. */
const PARTS_NAMED = Object.freeze(/** @type {const} */ (['prepare', 'checks', 'before_push', 'clean_up']));

/** @type {import('./shape.js').Parse<Component>} */
const component = (value, path) => {
  const raw = record(value, path);
  return {
    root: text(raw.root, `${path}.root`),
    kind: text(raw.kind, `${path}.kind`),
    file: nullable(text)(raw.file, `${path}.file`),
    packages: nullable(count)(raw.packages, `${path}.packages`) ?? 0,
    documents: nullable(count)(raw.documents, `${path}.documents`),
    isKnown: flag(raw.is_known, `${path}.is_known`),
  };
};

/** @type {import('./shape.js').Parse<Command>} */
const command = (value, path) => {
  const raw = record(value, path);
  const program = nullable(text)(raw.program, `${path}.program`);
  return { text: text(raw.text, `${path}.text`), missing: nullable(flag)(raw.is_here, `${path}.is_here`) === false ? program : null };
};

/** @type {import('./shape.js').Parse<Proposal>} */
const proposal = (value, path) => {
  const raw = record(value, path);
  return {
    id: text(raw.id, `${path}.id`),
    root: text(raw.root, `${path}.root`),
    kind: text(raw.kind, `${path}.kind`),
    name: text(raw.name, `${path}.name`),
    commands: list(command)(raw.commands, `${path}.commands`),
    runs: list((one, at) => {
      const script = record(one, at);
      return { text: text(script.text, `${at}.text`), more: count(script.more, `${at}.more`) };
    })(raw.runs, `${path}.runs`),
    saidBy: list((one, at) => {
      const source = record(one, at);
      return { file: text(source.file, `${at}.file`), line: nullable(count)(source.line, `${at}.line`) };
    })(raw.said_by, `${path}.said_by`),
    isUsual: oneOf(/** @type {const} */ (['named', 'usual', 'unclear']))(raw.certainty, `${path}.certainty`) === 'usual',
    part: oneOf(PARTS_NAMED)(raw.part, `${path}.part`),
    row: text(raw.row, `${path}.row`),
    stands: oneOf(/** @type {const} */ (['new', 'left_out', 'there', 'changed', 'yours']))(raw.stands, `${path}.stands`),
    now: nullable(text)(raw.now, `${path}.now`),
    isMarked: flag(raw.is_marked, `${path}.is_marked`),
  };
};

/** @param {Record<string, unknown>} raw what was found @param {string} path @returns {LeftAside} */
const leftAside = (raw, path) => {
  const at = `${path}.not_read`;
  const left = record(raw.not_read, at);
  const workflows = record(left.commands, `${at}.commands`);
  return {
    files: list((one, here) => {
      const unread = record(one, here);
      return { file: text(unread.file, `${here}.file`), why: text(unread.why, `${here}.why`) };
    })(left.files, `${at}.files`),
    workflows: Object.entries(workflows).map(([file, commands]) => ({ file, commands: count(commands, `${at}.commands`) })),
    unfit: count(left.unfit_commands, `${at}.unfit_commands`),
    packages: count(left.packages, `${at}.packages`),
    components: count(left.components, `${at}.components`),
    proposals: count(left.proposals, `${at}.proposals`),
    unnamed: count(left.unnamed_files, `${at}.unnamed_files`),
    repositories: list(text)(left.repositories, `${at}.repositories`),
    uncovered: list((one, here) => {
      const files = record(one, here);
      return { extension: text(files.extension, `${here}.extension`), files: count(files.files, `${here}.files`) };
    })(raw.uncovered, `${path}.uncovered`),
    untold: count(raw.not_told, `${path}.not_told`),
  };
};

/** @type {import('./shape.js').Parse<Pick<Extract<NewBase, { is: 'unsaid' }>, 'why' | 'remotes'>>} */
const whyUnsaid = oneWay(/** @type {Record<string, (rest: unknown, path: string) => Pick<Extract<NewBase, { is: 'unsaid' }>, 'why' | 'remotes'>>} */ ({
  not_shown: (rest, path) => ({ why: 'not_shown', remotes: [text(rest, path)] }),
  unknown: (rest, path) => ({ why: 'unknown', remotes: [text(rest, path)] }),
  any_of: (rest, path) => ({ why: 'any_of', remotes: list(text)(rest, path) }),
  no_remote: () => ({ why: 'no_remote', remotes: [] }),
}));

/** @type {import('./shape.js').Parse<NewBase>} */
const newBase = oneWay(/** @type {Record<string, (rest: unknown, path: string) => NewBase>} */ ({
  named: (rest, path) => ({ is: 'named', branch: text(rest, path) }),
  unsaid: (rest, path) => {
    const raw = record(rest, path);
    return { is: 'unsaid', ...whyUnsaid(raw.why, `${path}.why`), begins: nullable(text)(raw.begins, `${path}.begins`) };
  },
}));

/** @type {import('./shape.js').Parse<Standing>} */
const standing = (value, path) => {
  const raw = record(value, path);
  return {
    folder: text(raw.folder, `${path}.folder`),
    files: count(raw.files, `${path}.files`),
    hasSettings: flag(raw.has_settings, `${path}.has_settings`),
    components: list(component)(raw.components, `${path}.components`),
    proposals: list(proposal)(raw.proposals, `${path}.proposals`),
    withoutRoom: count(raw.without_room, `${path}.without_room`),
    notNamed: list((one, at) => {
      const row = record(one, at);
      return {
        part: oneOf(PARTS_NAMED)(row.part, `${at}.part`),
        row: text(row.row, `${at}.row`),
        command: text(row.command, `${at}.command`),
      };
    })(raw.not_named, `${path}.not_named`),
    questions: list((one, at) => {
      const question = record(one, at);
      return {
        root: text(question.root, `${at}.root`),
        kind: text(question.kind, `${at}.kind`),
        files: list(text)(question.files, `${at}.files`),
      };
    })(raw.questions, `${path}.questions`),
    left: leftAside(raw, path),
    base: nullable(newBase)(raw.base, `${path}.base`),
    digest: text(raw.digest, `${path}.digest`),
    made: list(text)(raw.made, `${path}.made`),
  };
};

/** @type {import('./shape.js').Parse<ChoiceFault>} */
const choice = oneWay(/** @type {Record<string, (rest: unknown, path: string) => ChoiceFault>} */ ({
  no_check: () => ({ is: 'no_check' }),
  unknown: (rest, path) => ({ is: 'unknown', id: text(rest, path) }),
  open: (rest, path) => ({ is: 'open', id: text(rest, path) }),
  is_there: (rest, path) => ({ is: 'is_there', id: text(rest, path) }),
  name_taken: (rest, path) => ({ is: 'name_taken', name: text(rest, path) }),
  row: (rest, path) => {
    const raw = record(rest, path);
    return { is: 'row', name: nullable(text)(raw.name, `${path}.name`), place: place(raw.place, `${path}.place`), why: fault(raw.why, `${path}.why`) };
  },
}));

/** @type {import('./shape.js').Parse<Refusal>} */
const refusal = oneWay(/** @type {Record<string, (rest: unknown, path: string) => Refusal>} */ ({
  changed: (rest, path) => ({ is: 'changed', standing: standing(rest, path) }),
  choice: (rest, path) => ({ is: 'choice', fault: choice(rest, path) }),
  by_hand: (rest, path) => ({ is: 'by_hand', rows: text(record(rest, path).rows, `${path}.rows`) }),
  runs_at_work: (rest, path) => ({ is: 'runs_at_work', runs: list(inTheWay)(record(rest, path).runs, `${path}.runs`) }),
  linked: () => ({ is: 'linked' }),
  not_written: () => ({ is: 'not_written' }),
}));

/** @type {import('./shape.js').Parse<ProjectAnswer>} */
const aboutProject = oneWay(/** @type {Record<string, (rest: unknown, path: string) => ProjectAnswer>} */ ({
  stands: (rest, path) => ({ kind: 'stands', standing: standing(rest, path) }),
  closed: (rest, path) => ({ kind: 'closed', why: oneOf(CLOSED)(rest, path) }),
  refused: (rest, path) => ({ kind: 'refused', refusal: refusal(rest, path) }),
}));

/** @type {import('./shape.js').Parse<ProjectAnswer>} */
const answer = oneWay(/** @type {Record<string, (rest: unknown, path: string) => ProjectAnswer>} */ ({
  project: aboutProject,
  not_understood: () => ({ kind: 'closed', why: 'not_understood' }),
}));

/**
 * What the machine answered under its seal.
 * @param {unknown} opened the parsed JSON
 * @returns {ProjectAnswer}
 * @throws {import('./shape.js').ContractError} when the answer is not of that shape
 */
export const parseProjectAnswer = (opened) => answer(opened, '$');
