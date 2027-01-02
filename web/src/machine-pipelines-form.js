// @ts-check
/**
 * The description of a pipeline as a person changes it: step by step, or as the text of its file. One of the
 * two is what the person writes, and the machine makes the other of it, so that both always say the same. What
 * is supposed of a run to see its way is kept beside them and is no part of what is saved. Pure.
 */

import { withLast } from './machine-rows.js';

/** @typedef {import('./machine-pipelines.js').Standing} Standing */
/** @typedef {import('./machine-pipelines.js').Step} Step */
/** What a text is, and what it means. @typedef {Pick<Standing, 'text' | 'reads'>} Read */

/** A command as it is typed. @typedef {import('./machine-rows.js').Row<{ name: string, command: string }>} TypedCommand */

/**
 * A step as it is typed: lists are texts that the person separates, and `hasOwn` is whether commands of its own
 * judge in a step of checks.
 * @typedef {import('./machine-rows.js').Row<{
 *   name: string,
 *   does: string,
 *   instructions: string,
 *   question: string,
 *   outcomes: string,
 *   hasOwn: boolean,
 *   run: readonly TypedCommand[],
 *   expect: string,
 *   when: Readonly<Record<string, readonly string[]>>,
 *   whenChanged: string,
 *   attempts: string,
 *   beside: boolean,
 * }>} TypedStep
 */

/** What of a description is in sight. @typedef {'graph' | 'steps' | 'text'} View */

/**
 * What is typed: `as` is what the person writes, and `of` the text that the steps are put into. `outcomes` and
 * `changed` are supposed of a run, the files one on each line.
 * @typedef {{
 *   view: View,
 *   as: 'steps' | 'text',
 *   text: string,
 *   of: string,
 *   title: string,
 *   steps: readonly TypedStep[],
 *   outcomes: Readonly<Record<string, string>>,
 *   changed: string,
 * }} Typed
 */

/** @typedef {import('./machine-form-desk.js').Form<Standing, Typed>} PipelineForm */

/** What a name of a pipeline or of a step is like. */
const NAME = /^[a-z0-9][a-z0-9-]{0,39}$/;

/** @param {string} name */
export const isName = (name) => NAME.test(name);

/** The parts of a text that a sign separates. @param {string} text @param {string | RegExp} by */
const parts = (text, by) => text.split(by).map((part) => part.trim()).filter((part) => part !== '');

/** What a step can come to, as it is typed. @param {Pick<TypedStep, 'does' | 'outcomes'>} step */
export const outcomesOf = ({ does, outcomes }) => (does === 'answer' || does === 'decision' ? parts(outcomes, ',') : []);

/** @param {Step} step @param {number} was @returns {TypedStep} */
const typedStep = (step, was) => ({
  key: `r${was + 1}`,
  was,
  name: step.name,
  does: step.does,
  instructions: step.instructions ?? '',
  question: step.question ?? '',
  outcomes: step.outcomes.join(', '),
  hasOwn: step.run.length > 0,
  run: step.run.map((command, at) => ({ ...command, key: `r${at + 1}`, was: at })),
  expect: step.expect,
  when: step.when,
  whenChanged: step.whenChanged.join('\n'),
  attempts: step.attempts === null ? '' : String(step.attempts),
  beside: step.beside,
});

/**
 * What a person begins with who was shown a description: its steps, or its text where it has none.
 * @param {Read} shown
 * @returns {Typed}
 */
export const typedOf = ({ text, reads: { plan } }) => ({
  view: plan === null ? 'text' : 'graph',
  as: plan === null ? 'text' : 'steps',
  text,
  of: text,
  title: plan?.title ?? '',
  steps: plan?.steps.map(typedStep) ?? [],
  outcomes: {},
  changed: '',
});

/** Whether no file and no yw describes it yet. @param {Standing} standing */
export const isNew = ({ digest, canChange, text }) => digest === null && canChange && text === '';

/** What a new one begins with that is no copy. @type {Typed} */
const NOTHING_YET = Object.freeze({ view: 'steps', as: 'steps', text: '', of: '', title: '', steps: [], outcomes: {}, changed: '' });

/** What a person begins with at a description as it stands. @param {Standing} standing */
const begun = (standing) => (isNew(standing) ? NOTHING_YET : typedOf(standing));

/** @param {Standing} standing @returns {PipelineForm} */
export const formOf = (standing) => ({ standing, typed: begun(standing), hasMoved: false });

/** Whether a number of attempts is one, or says nothing. @param {string} attempts */
const isCount = (attempts) => /^\s*\d{0,3}\s*$/.test(attempts);

/** A step as the machine is told it, with what its kind has and nothing else. @param {TypedStep} step */
const wantedStep = ({ name, does, instructions, question, hasOwn, run, expect, when, whenChanged, attempts, beside, ...step }) => {
  const own = does === 'checks' && hasOwn;
  const judges = does === 'checks' || does === 'review';
  const outcomes = outcomesOf({ does, ...step });
  const led = Object.entries(when).filter(([, allowed]) => allowed.length > 0);
  const files = own ? parts(whenChanged, '\n') : [];
  return {
    name: name.trim(),
    does,
    ...((does === 'work' || does === 'answer') && instructions.trim() !== '' ? { instructions } : {}),
    ...(does === 'decision' ? { question: question.trim() } : {}),
    ...(outcomes.length > 0 ? { outcomes } : {}),
    ...(own ? { run: run.map((one) => ({ name: one.name.trim(), command: one.command })) } : {}),
    ...(own && expect !== 'pass' ? { expect } : {}),
    ...(led.length > 0 ? { when: Object.fromEntries(led) } : {}),
    ...(files.length > 0 ? { when_changed: files } : {}),
    ...(judges && attempts.trim() !== '' && isCount(attempts) ? { attempts: Number(attempts) } : {}),
    ...((own || does === 'review') && beside ? { beside } : {}),
  };
};

/** What a description is to say. @param {{ typed: Typed }} form @returns {Readonly<Record<string, unknown>>} */
export const wantedOf = ({ typed: { as, text, of, title, steps } }) => (as === 'text' ? { text } : { steps: { of, title: title.trim(), steps: steps.map(wantedStep) } });

/** What is supposed of a run. @param {Typed} typed */
export const supposedOf = ({ outcomes, changed }) => {
  const files = parts(changed, '\n');
  return { outcomes, changed: files.length === 0 ? null : files };
};

/**
 * Why a form cannot be sent: a number of attempts is none, which the machine could not read.
 * @param {{ typed: Typed }} form
 * @returns {{ place: string, field: 'attempts' } | null}
 */
export const stopOf = ({ typed: { as, steps } }) => {
  const wrong = as === 'text' ? undefined : steps.find(({ does, attempts }) => (does === 'checks' || does === 'review') && !isCount(attempts));
  return wrong === undefined ? null : { place: `steps.${wrong.key}.attempts`, field: 'attempts' };
};

/** Whether the description would say what stands. @param {PipelineForm} form */
export const asksNothing = (form) => {
  const { standing, typed } = form;
  return typed.as === 'text'
    ? typed.text === standing.text
    : stopOf(form) === null && typed.of === standing.text && JSON.stringify(wantedOf({ typed })) === JSON.stringify(wantedOf({ typed: begun(standing) }));
};

/** The form once the description is another: what the person wrote stays, and is compared with what stands now. @param {PipelineForm} form @param {Standing} standing @returns {PipelineForm} */
export const movedTo = ({ typed }, standing) => ({ standing, typed, hasMoved: true });

/**
 * The same with another view in sight. What the person writes from then on is made of what the machine read of
 * the draft; `null` where it read none that can be shown so.
 * @param {Typed} typed
 * @param {View} view
 * @param {Read | null} looked what the draft is, `null` while that is not known
 * @returns {Typed | null}
 */
export function seenAs(typed, view, looked) {
  if (view === 'graph' || view === typed.as) {
    return { ...typed, view };
  }
  if (looked === null) {
    return null;
  }
  if (view === 'text') {
    return { ...typed, view, as: 'text', text: looked.text };
  }
  return looked.reads.plan === null ? null : { ...typedOf(looked), view, outcomes: typed.outcomes, changed: typed.changed };
}

/** A new description that begins as a copy of another. @param {Read} source @returns {Typed} */
export const copied = (source) => ({ ...typedOf(source), view: 'steps' });

/** The text of an earlier version in place of what is written. @param {Typed} typed @param {string} text @returns {Typed} */
export const withText = (typed, text) => ({ ...typed, view: 'text', as: 'text', text });

/** A step with these fields. @param {Typed} typed @param {string} key @param {Partial<Omit<TypedStep, 'key' | 'was'>>} fields @returns {Typed} */
export function withStep(typed, key, fields) {
  const before = typed.steps.find((step) => step.key === key)?.name;
  const { name } = fields;
  // Conditions name a step, so they follow it to its new name.
  const isRenamed = name !== undefined && before !== undefined && typed.steps.filter((step) => step.name === before).length === 1;
  /** @param {TypedStep['when']} when */
  const followed = (when) => (isRenamed && Object.hasOwn(when, before)
    ? Object.fromEntries(Object.entries(when).map(([named, allowed]) => [named === before ? name : named, allowed]))
    : when);
  return { ...typed, steps: typed.steps.map((step) => ({ ...step, when: followed(step.when), ...(step.key === key ? fields : {}) })) };
}

/** A step more, last. @param {Typed} typed @param {string} does @returns {Typed} */
export const withNewStep = (typed, does) => ({
  ...typed,
  steps: withLast(typed.steps, {
    was: null, name: '', does, instructions: '', question: '', outcomes: '', hasOwn: false, run: [], expect: 'pass', when: {}, whenChanged: '', attempts: '', beside: false,
  }),
});

/** @param {Typed} typed @param {string} key @returns {Typed} */
export const withoutStep = (typed, key) => ({ ...typed, steps: typed.steps.filter((step) => step.key !== key) });

/** A step one place up or down. @param {Typed} typed @param {string} key @param {1 | -1} by @returns {Typed} */
export function withStepMoved(typed, key, by) {
  const at = typed.steps.findIndex((step) => step.key === key);
  const other = typed.steps[at + by];
  const moved = typed.steps[at];
  if (moved === undefined || other === undefined) {
    return typed;
  }
  const steps = [...typed.steps];
  steps[at] = other;
  steps[at + by] = moved;
  return { ...typed, steps };
}

/** Whether a step is taken after an outcome of an earlier one. @param {Typed} typed @param {string} key @param {string} named @param {string} outcome @param {boolean} isAllowed @returns {Typed} */
export const withCondition = (typed, key, named, outcome, isAllowed) => {
  const when = typed.steps.find((step) => step.key === key)?.when ?? {};
  const others = (when[named] ?? []).filter((one) => one !== outcome);
  return withStep(typed, key, { when: { ...when, [named]: isAllowed ? [...others, outcome] : others } });
};

/** What a step is supposed to come to, nothing where that is empty. @param {Typed} typed @param {string} named @param {string} outcome @returns {Typed} */
export const withSupposed = (typed, named, outcome) => {
  const { [named]: _, ...others } = typed.outcomes;
  return { ...typed, outcomes: outcome === '' ? others : { ...others, [named]: outcome } };
};

/** The commands of a step, changed. @param {Typed} typed @param {string} key @param {(run: readonly TypedCommand[]) => readonly TypedCommand[]} change @returns {Typed} */
const withRun = (typed, key, change) => withStep(typed, key, { run: change(typed.steps.find((step) => step.key === key)?.run ?? []) });

/** A command more. @param {Typed} typed @param {string} key @returns {Typed} */
export const withNewCommand = (typed, key) => withRun(typed, key, (run) => withLast(run, { was: null, name: '', command: '' }));

/** @param {Typed} typed @param {string} key @param {string} row @param {Partial<Pick<TypedCommand, 'name' | 'command'>>} words @returns {Typed} */
export const withCommand = (typed, key, row, words) => withRun(typed, key, (run) => run.map((one) => (one.key === row ? { ...one, ...words } : one)));

/** @param {Typed} typed @param {string} key @param {string} row @returns {Typed} */
export const withoutCommand = (typed, key, row) => withRun(typed, key, (run) => run.filter((one) => one.key !== row));

/**
 * What a step can be taken after: each outcome of the steps before it, and what its conditions name besides, which
 * no step before it comes to.
 * @param {Typed} typed
 * @param {string} key
 * @returns {readonly { named: string, outcome: string, isThere: boolean, isAllowed: boolean }[]}
 */
export function conditionsOf({ steps }, key) {
  const at = steps.findIndex((step) => step.key === key);
  const when = steps[at]?.when ?? {};
  const before = steps.slice(0, at).flatMap((step) => outcomesOf(step).map((outcome) => ({ named: step.name, outcome })));
  const isBefore = (/** @type {string} */ named, /** @type {string} */ outcome) => before.some((one) => one.named === named && one.outcome === outcome);
  return [
    ...before.map((one) => ({ ...one, isThere: true, isAllowed: when[one.named]?.includes(one.outcome) ?? false })),
    ...Object.entries(when).flatMap(([named, allowed]) => allowed.filter((outcome) => !isBefore(named, outcome)).map((outcome) => ({ named, outcome, isThere: false, isAllowed: true }))),
  ];
}
