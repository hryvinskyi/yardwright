// @ts-check
/**
 * The pipelines of a machine, as it tells them to whoever has its code: which there are, what the description
 * of one says and means, and what a draft of it would be. Parsed from what was opened. Pure.
 */

import { count, flag, instant, list, nullable, oneOf, oneWay, record, text } from './shape.js';

/** What a step can do, in the order a person picks from. */
export const KINDS = Object.freeze(/** @type {const} */ (['answer', 'approval', 'decision', 'work', 'checks', 'review']));

/**
 * A step by the fields of its description. `does` is one of the kinds, or a word that no run knows; `run` is
 * empty where the required checks judge; `when` is what earlier steps have to come to for a run to take it.
 * @typedef {{
 *   name: string,
 *   does: string,
 *   instructions: string | null,
 *   question: string | null,
 *   outcomes: readonly string[],
 *   run: readonly { name: string, command: string, on: string | null }[],
 *   expect: string,
 *   when: Readonly<Record<string, readonly string[]>>,
 *   whenChanged: readonly string[],
 *   attempts: number | null,
 *   beside: boolean,
 * }} Step
 */

/** What a run comes to at the end of its way. @typedef {'pull_request' | 'answer'} End */

/** A way of a run, and the outcomes that lead along it. @typedef {{ outcomes: Readonly<Record<string, string>>, steps: readonly string[], ends: End }} Way */

/** @typedef {{ title: string, steps: readonly Step[], ways: readonly Way[] }} Plan */

/** What a text means: a pipeline, or why no run can follow it. @typedef {{ plan: Plan, unfit: null } | { plan: null, unfit: string }} Reads */

/** @typedef {{ name: string, title: string | null, unfit: string | null, hasFile: boolean, canChange: boolean }} Listed */

/** @typedef {{ number: number, since: Date }} Version */

/**
 * A description as it stands, or as a version of it was; `text` is empty where there is no such pipeline, and
 * `digest` is `null` where no file describes it.
 * @typedef {{
 *   name: string,
 *   text: string,
 *   reads: Reads,
 *   digest: string | null,
 *   canChange: boolean,
 *   version: number | null,
 *   versions: readonly Version[],
 *   made: readonly string[],
 * }} Standing
 */

/** What decides about a step: what the step of a name comes to, or which files the work changes. @typedef {{ step: string } | 'files'} Because */

/** Whether a run takes a step, by what is supposed of it. @typedef {{ name: string, passage: 'taken' | 'left_out' | 'not_known', because: Because | null }} Tried */

/** A place where a draft differs from what stands. @typedef {{ from: number, to: number, lines: readonly { fate: 'kept' | 'removed' | 'added', text: string }[] }} Place */

/**
 * What a draft would be: its text, what it means, the way of a run that something is supposed of, `null` where
 * none can follow it, and how it differs from what stands.
 * @typedef {{ text: string, reads: Reads, tried: { steps: readonly Tried[], ends: End | null } | null, changes: readonly Place[] }} Looked
 */

/** @typedef {'unusable' | 'not_there' | 'too_long' | 'not_understood'} NotShown */

/** Why nothing was written besides that the description is another by now. @typedef {{ is: 'unfit', why: string } | { is: 'linked' | 'not_written' }} Refusal */

/** @typedef {{ kind: 'closed', why: NotShown }} Closed */

/** What is answered about one description. @typedef {{ kind: 'stands', standing: Standing } | Closed | { kind: 'refused', refusal: { is: 'changed', standing: Standing } | Refusal }} DescriptionAnswer */

/** @typedef {DescriptionAnswer | { kind: 'listed', pipelines: readonly Listed[] } | { kind: 'looked', looked: Looked }} PipelinesAnswer */

/**
 * The fields of a record whose names are not known before.
 * @template T
 * @param {import('./shape.js').Parse<T>} each
 * @returns {import('./shape.js').Parse<Readonly<Record<string, T>>>}
 */
const byName = (each) => (value, path) => Object.fromEntries(
  Object.entries(record(value, path)).map(([name, one]) => [name, each(one, `${path}.${name}`)]),
);

/** A list that is left out where it is empty. @template T @param {import('./shape.js').Parse<T>} each @returns {import('./shape.js').Parse<readonly T[]>} */
const some = (each) => (value, path) => nullable(list(each))(value, path) ?? [];

/** @type {import('./shape.js').Parse<Step>} */
const step = (value, path) => {
  const raw = record(value, path);
  return {
    name: text(raw.name, `${path}.name`),
    does: text(raw.does, `${path}.does`),
    instructions: nullable(text)(raw.instructions, `${path}.instructions`),
    question: nullable(text)(raw.question, `${path}.question`),
    outcomes: some(text)(raw.outcomes, `${path}.outcomes`),
    run: some((one, at) => {
      const command = record(one, at);
      return { name: text(command.name, `${at}.name`), command: text(command.command, `${at}.command`), on: nullable(text)(command.on, `${at}.on`) };
    })(raw.run, `${path}.run`),
    expect: nullable(text)(raw.expect, `${path}.expect`) ?? 'pass',
    when: nullable(byName(list(text)))(raw.when, `${path}.when`) ?? {},
    whenChanged: some(text)(raw.when_changed, `${path}.when_changed`),
    attempts: nullable(count)(raw.attempts, `${path}.attempts`),
    beside: nullable(flag)(raw.beside, `${path}.beside`) ?? false,
  };
};

const end = oneOf(/** @type {const} */ (['pull_request', 'answer']));

/** @type {import('./shape.js').Parse<Plan>} */
const plan = (value, path) => {
  const raw = record(value, path);
  return {
    title: text(raw.title, `${path}.title`),
    steps: list(step)(raw.steps, `${path}.steps`),
    ways: list((one, at) => {
      const way = record(one, at);
      return {
        outcomes: byName(text)(way.outcomes, `${at}.outcomes`),
        steps: list(text)(way.steps, `${at}.steps`),
        ends: end(way.ends, `${at}.ends`),
      };
    })(raw.ways, `${path}.ways`),
  };
};

/** @type {import('./shape.js').Parse<Reads>} */
const reads = oneWay(/** @type {Record<string, (rest: unknown, path: string) => Reads>} */ ({
  fits: (rest, path) => ({ plan: plan(rest, path), unfit: null }),
  unfit: (rest, path) => ({ plan: null, unfit: text(rest, path) }),
}));

/** @type {import('./shape.js').Parse<Standing>} */
const standing = (value, path) => {
  const raw = record(value, path);
  return {
    name: text(raw.name, `${path}.name`),
    text: text(raw.text, `${path}.text`),
    reads: reads(raw.reads, `${path}.reads`),
    digest: nullable(text)(raw.digest, `${path}.digest`),
    canChange: flag(raw.can_change, `${path}.can_change`),
    version: nullable(count)(raw.version, `${path}.version`),
    versions: list((one, at) => {
      const version = record(one, at);
      return { number: count(version.number, `${at}.number`), since: instant(version.since, `${at}.since`) };
    })(raw.versions, `${path}.versions`),
    made: list(text)(raw.made, `${path}.made`),
  };
};

/** @type {import('./shape.js').Parse<Because>} */
const because = oneWay(/** @type {Record<string, (rest: unknown, path: string) => Because>} */ ({
  step: (rest, path) => ({ step: text(rest, path) }),
  files: () => 'files',
}));

/** @type {import('./shape.js').Parse<Looked>} */
const looked = (value, path) => {
  const raw = record(value, path);
  return {
    text: text(raw.text, `${path}.text`),
    reads: reads(raw.reads, `${path}.reads`),
    tried: nullable((one, at) => {
      const tried = record(one, at);
      return {
        steps: list((each, here) => {
          const passed = record(each, here);
          return {
            name: text(passed.name, `${here}.name`),
            passage: oneOf(/** @type {const} */ (['taken', 'left_out', 'not_known']))(passed.passage, `${here}.passage`),
            because: nullable(because)(passed.because, `${here}.because`),
          };
        })(tried.steps, `${at}.steps`),
        ends: nullable(end)(tried.ends, `${at}.ends`),
      };
    })(raw.tried, `${path}.tried`),
    changes: list((one, at) => {
      const place = record(one, at);
      return {
        from: count(place.from_line, `${at}.from_line`),
        to: count(place.to_line, `${at}.to_line`),
        lines: list((each, here) => {
          const line = record(each, here);
          return { fate: oneOf(/** @type {const} */ (['kept', 'removed', 'added']))(line.fate, `${here}.fate`), text: text(line.text, `${here}.text`) };
        })(place.lines, `${at}.lines`),
      };
    })(raw.changes, `${path}.changes`),
  };
};

/** @type {Record<string, (rest: unknown, path: string) => DescriptionAnswer>} */
const ABOUT_ONE = {
  stands: (rest, path) => ({ kind: 'stands', standing: standing(rest, path) }),
  closed: (rest, path) => ({ kind: 'closed', why: oneOf(/** @type {const} */ (['unusable', 'not_there', 'too_long']))(rest, path) }),
  refused: (rest, path) => ({
    kind: 'refused',
    refusal: oneWay(/** @type {Record<string, (rest: unknown, path: string) => { is: 'changed', standing: Standing } | Refusal>} */ ({
      changed: (now, at) => ({ is: 'changed', standing: standing(now, at) }),
      unfit: (why, at) => ({ is: 'unfit', why: text(why, at) }),
      linked: () => ({ is: 'linked' }),
      not_written: () => ({ is: 'not_written' }),
    }))(rest, path),
  }),
};

/** @type {Record<string, (rest: unknown, path: string) => PipelinesAnswer>} */
const ABOUT_ALL = {
  ...ABOUT_ONE,
  listed: (rest, path) => ({
    kind: 'listed',
    pipelines: list((one, at) => {
      const raw = record(one, at);
      return {
        name: text(raw.name, `${at}.name`),
        title: nullable(text)(raw.title, `${at}.title`),
        unfit: nullable(text)(raw.unfit, `${at}.unfit`),
        hasFile: flag(raw.has_file, `${at}.has_file`),
        canChange: flag(raw.can_change, `${at}.can_change`),
      };
    })(record(rest, path).pipelines, `${path}.pipelines`),
  }),
  looked: (rest, path) => ({ kind: 'looked', looked: looked(rest, path) }),
};

/**
 * What a machine answers about its pipelines, each in one of these ways.
 * @template A
 * @param {Record<string, (rest: unknown, path: string) => A>} ways
 * @returns {import('./shape.js').Parse<A | Closed>}
 */
const answer = (ways) => oneWay(/** @type {Record<string, (rest: unknown, path: string) => A | Closed>} */ ({
  pipelines: oneWay(ways),
  not_understood: () => ({ kind: 'closed', why: 'not_understood' }),
}));

const aboutAll = answer(ABOUT_ALL);
const aboutOne = answer(ABOUT_ONE);

/**
 * What the machine answered under its seal.
 * @param {unknown} opened the parsed JSON
 * @returns {PipelinesAnswer}
 * @throws {import('./shape.js').ContractError} when the answer is not of that shape
 */
export const parsePipelinesAnswer = (opened) => aboutAll(opened, '$');

/**
 * What it answered about one description.
 * @param {unknown} opened the parsed JSON
 * @returns {DescriptionAnswer}
 * @throws {import('./shape.js').ContractError} when the answer is not of that shape
 */
export const parseDescriptionAnswer = (opened) => aboutOne(opened, '$');
