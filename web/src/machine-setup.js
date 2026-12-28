// @ts-check
/**
 * How the runs of a machine work, as the machine tells it to the person whose machine it is
 * (`GET /ui/api/run-listeners/{checkout}/asks/{ask}`), parsed: who works, what a pull request looks
 * like, and what of it can be chosen there. Pure: nothing here reads or draws.
 */

import { ContractError, flag, isRecord, list, nullable, oneOf, record, text } from './shape.js';

/** @typedef {import('./shape.js').Parse<string>} ParseText */

/**
 * What stands for a program that the file of the machine names and yw does not know there: the machine
 * does not tell its words, which can be a path. No program has this id.
 */
export const UNKNOWN_PROGRAM = '?';

/**
 * An agent as the file names it, each word `''` where it names none: the id of its program, or
 * `UNKNOWN_PROGRAM`; its model; and how much it is told to reason.
 * @typedef {{ program: string, model: string, effort: string }} SetAgent
 */

/** An agent of the file. `isTimed`: the file bounds its time too. @typedef {SetAgent & { isTimed: boolean }} FileAgent */

/** Which agents a profile names; `null` for one that stays as it is without the profile. @typedef {{ name: string, implementer: FileAgent | null, reviewer: FileAgent | null }} FileProfile */

/**
 * What the work of runs begins from and is published against: a branch, on a remote or of the checkout
 * itself; or something that only the file can change.
 * @typedef {{ kind: 'branch', remote: string | null, branch: string } | { kind: 'in-file' }} Base
 */

/** Which template the text of a pull request fills. @typedef {'none' | 'repository' | 'own'} Template */

/**
 * The template a person keeps on the machine: its text; none, `''`; or a file that is not read, `null`.
 * @typedef {string | null} OwnTemplate
 */

/**
 * @typedef {object} Setup
 * @property {FileAgent} implementer
 * @property {FileAgent} reviewer
 * @property {readonly FileProfile[]} profiles by name
 * @property {string | null} pipeline the one of an item that no label leads elsewhere; `null` when what
 *   the file says of pipelines cannot be used
 * @property {Base} base
 * @property {string} prefix what branches begin with; `''` for the handle of the member
 * @property {boolean} describes whether the title of the item and the account of the work are told
 * @property {boolean} drafts whether a pull request opens as a draft
 * @property {Template} template
 * @property {OwnTemplate} own
 */

/**
 * A program that can be chosen, with how much it can be told to reason. `isExplicit`: a run works in it
 * only where it is named; else the machine can choose it as well.
 * @typedef {{ id: string, name: string, efforts: readonly string[], isExplicit: boolean }} Program
 */

/**
 * The setup as it stands, with what tells whether it is still this one, what can be chosen there, the
 * runs that go on only while pull requests are described, and the changes the machine made last, by the
 * key that the page gave to each.
 * @typedef {object} Standing
 * @property {Setup} setup
 * @property {string} digest
 * @property {readonly Program[]} programs
 * @property {readonly { name: string, title: string }[]} pipelines those a run can follow, by name
 * @property {readonly string[]} described
 * @property {readonly string[]} made
 */

/** Why the machine has nothing to show: it has no settings of runs, or cannot use them. @typedef {'no_file' | 'unusable'} Closed */

/** Why runs at work would not go on: their pull requests are to be described, or an older yw leads them. @typedef {'described' | 'led_by_an_older_yw'} InTheWay */

/**
 * Why the machine changed nothing: the file is another one by now; this field cannot be so; these runs
 * would not go on; a file of it is a link; or it could not be written.
 * @typedef {{ is: 'changed', standing: Standing }
 *   | { is: 'field', field: string, why: string }
 *   | { is: 'runs_at_work', runs: readonly string[], why: InTheWay }
 *   | { is: 'linked' | 'not_written' }} Refusal
 */

/** @typedef {{ kind: 'stands', standing: Standing } | { kind: 'closed', why: Closed } | { kind: 'refused', refusal: Refusal }} SetupAnswer */

/**
 * A choice as the machine writes it: its name, or an object whose one field is its name and holds the
 * rest of it.
 * @type {import('./shape.js').Parse<{ name: string, rest: unknown }>}
 */
const choice = (value, path) => {
  const [field, ...others] = isRecord(value) ? Object.entries(value) : [];
  if (field === undefined) {
    return { name: text(value, path), rest: undefined };
  }
  if (others.length > 0) {
    throw new ContractError(path, 'one field');
  }
  return { name: field[0], rest: field[1] };
};

/**
 * Parses a choice by the parser that its name leads to.
 * @template T
 * @param {Readonly<Record<string, (rest: unknown, path: string) => T>>} each
 * @returns {import('./shape.js').Parse<T>}
 */
const oneWay = (each) => (value, path) => {
  const { name, rest } = choice(value, path);
  const parse = Object.hasOwn(each, name) ? each[name] : undefined;
  if (parse === undefined) {
    throw new ContractError(path, Object.keys(each).join(' or '));
  }
  return parse(rest, `${path}.${name}`);
};

/** A word the machine leaves out where it has none. @type {ParseText} */
const word = (value, path) => nullable(text)(value, path) ?? '';

/** @type {import('./shape.js').Parse<FileAgent>} */
const agent = (value, path) => {
  const raw = record(value, path);
  return {
    program: oneWay({ any: () => '', named: text, unknown: () => UNKNOWN_PROGRAM })(raw.program, `${path}.program`),
    model: word(raw.model, `${path}.model`),
    effort: word(raw.effort, `${path}.effort`),
    isTimed: flag(raw.is_timed, `${path}.is_timed`),
  };
};

/** What an object holds under each of its names, in their order. @template T @param {(name: string, value: unknown, path: string) => T} each @returns {import('./shape.js').Parse<T[]>} */
const byName = (each) => (value, path) => Object.entries(record(value, path))
  .sort(([one], [other]) => (one < other ? -1 : 1))
  .map(([name, held]) => each(name, held, `${path}.${name}`));

const profiles = byName((name, value, path) => {
  const raw = record(value, path);
  return {
    name,
    implementer: nullable(agent)(raw.implementer, `${path}.implementer`),
    reviewer: nullable(agent)(raw.reviewer, `${path}.reviewer`),
  };
});

/** @type {import('./shape.js').Parse<Base>} */
const base = oneWay(/** @type {Record<string, (rest: unknown, path: string) => Base>} */ ({
  remote: (rest, path) => {
    const raw = record(rest, path);
    return { kind: 'branch', remote: text(raw.remote, `${path}.remote`), branch: text(raw.branch, `${path}.branch`) };
  },
  local: (rest, path) => ({ kind: 'branch', remote: null, branch: text(rest, path) }),
  in_file: () => ({ kind: 'in-file' }),
}));

/** @type {readonly Template[]} */
const TEMPLATES = ['none', 'repository', 'own'];

/** @type {import('./shape.js').Parse<OwnTemplate>} */
const ownTemplate = oneWay(/** @type {Record<string, (rest: unknown, path: string) => OwnTemplate>} */ ({
  absent: () => '',
  text,
  in_file: () => null,
}));

/** @type {import('./shape.js').Parse<Setup>} */
const setup = (value, path) => {
  const raw = record(value, path);
  const look = record(raw.pull_request, `${path}.pull_request`);
  return {
    implementer: agent(raw.implementer, `${path}.implementer`),
    reviewer: agent(raw.reviewer, `${path}.reviewer`),
    profiles: profiles(raw.profiles, `${path}.profiles`),
    pipeline: nullable(text)(raw.pipeline, `${path}.pipeline`),
    base: base(raw.base, `${path}.base`),
    prefix: word(raw.branch_prefix, `${path}.branch_prefix`),
    describes: flag(look.describe, `${path}.pull_request.describe`),
    drafts: flag(look.draft, `${path}.pull_request.draft`),
    template: oneOf(TEMPLATES)(look.template, `${path}.pull_request.template`),
    own: ownTemplate(look.own_template, `${path}.pull_request.own_template`),
  };
};

/** @type {import('./shape.js').Parse<Program>} */
const program = (value, path) => {
  const raw = record(value, path);
  return {
    id: text(raw.id, `${path}.id`),
    name: text(raw.name, `${path}.name`),
    efforts: list(text)(raw.efforts, `${path}.efforts`),
    isExplicit: flag(raw.is_explicit, `${path}.is_explicit`),
  };
};

const pipelines = byName((name, value, path) => ({ name, title: oneWay({ fit: text, unfit: () => null })(value, path) }));

/** @type {import('./shape.js').Parse<Standing>} */
const standing = (value, path) => {
  const raw = record(value, path);
  return {
    setup: setup(raw.setup, `${path}.setup`),
    digest: text(raw.digest, `${path}.digest`),
    programs: list(program)(raw.programs, `${path}.programs`),
    pipelines: pipelines(raw.pipelines, `${path}.pipelines`)
      .flatMap(({ name, title }) => (title === null ? [] : [{ name, title }])),
    described: list(text)(raw.described, `${path}.described`),
    made: list(text)(raw.made, `${path}.made`),
  };
};

/** @type {readonly Closed[]} */
const CLOSED = ['no_file', 'unusable'];

/** @type {readonly InTheWay[]} */
const IN_THE_WAY = ['described', 'led_by_an_older_yw'];

/** @type {import('./shape.js').Parse<Refusal>} */
const refusal = oneWay(/** @type {Record<string, (rest: unknown, path: string) => Refusal>} */ ({
  changed: (rest, path) => ({ is: 'changed', standing: standing(rest, path) }),
  field: (rest, path) => {
    const raw = record(rest, path);
    return { is: 'field', field: text(raw.field, `${path}.field`), why: text(raw.why, `${path}.why`) };
  },
  runs_at_work: (rest, path) => {
    const raw = record(rest, path);
    return { is: 'runs_at_work', runs: list(text)(raw.runs, `${path}.runs`), why: oneOf(IN_THE_WAY)(raw.why, `${path}.why`) };
  },
  linked: () => ({ is: 'linked' }),
  not_written: () => ({ is: 'not_written' }),
}));

/** @type {import('./shape.js').Parse<SetupAnswer>} */
const answer = oneWay(/** @type {Record<string, (rest: unknown, path: string) => SetupAnswer>} */ ({
  stands: (rest, path) => ({ kind: 'stands', standing: standing(rest, path) }),
  closed: (rest, path) => ({ kind: 'closed', why: oneOf(CLOSED)(rest, path) }),
  refused: (rest, path) => ({ kind: 'refused', refusal: refusal(rest, path) }),
}));

/**
 * What the machine answered; `null` while it did not.
 * @param {unknown} body the parsed JSON
 * @returns {SetupAnswer | null}
 * @throws {ContractError} when the answer is not of that shape
 */
export const parseSetupAnswer = (body) => nullable(answer)(record(body, '$').answer, '$.answer');
