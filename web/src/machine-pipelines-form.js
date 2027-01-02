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

/** A command as it is typed. @typedef {import('./machine-rows.js').Row<{ name: string, command: string, on: string | null }>} TypedCommand */

/**
 * Outcomes of an earlier step that lead to a step. `of` is the key of that step, whatever it is called, and `null`
 * where no step had the name; `named` is that name.
 * @typedef {{ of: string | null, named: string, allowed: readonly string[] }} Condition
 */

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
 *   when: readonly Condition[],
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

/** A field of a step that keeps a form from being sent. @typedef {'run' | 'attempts'} Fault */

/** @typedef {import('./machine-form-desk.js').Form<Standing, Typed>} PipelineForm */

/** What a name of a pipeline or of a step is like. */
const NAME = /^[a-z0-9][a-z0-9-]{0,39}$/;

/** @param {string} name */
export const isName = (name) => NAME.test(name);

/** The parts of a text that a sign separates. @param {string} text @param {string | RegExp} by */
const parts = (text, by) => text.split(by).map((part) => part.trim()).filter((part) => part !== '');

/** What a step can come to, as it is typed. @param {Pick<TypedStep, 'does' | 'outcomes'>} step */
export const outcomesOf = ({ does, outcomes }) => (does === 'answer' || does === 'decision' ? parts(outcomes, ',') : []);

/** The key of the step at a place of a description. @param {number} at */
const keyAt = (at) => `r${at + 1}`;

/** @param {Step} step @param {number} was @param {readonly Step[]} steps @returns {TypedStep} */
const typedStep = (step, was, steps) => ({
  key: keyAt(was),
  was,
  name: step.name,
  does: step.does,
  instructions: step.instructions ?? '',
  question: step.question ?? '',
  outcomes: step.outcomes.join(', '),
  hasOwn: step.run.length > 0,
  run: step.run.map((command, at) => ({ ...command, key: `r${at + 1}`, was: at })),
  expect: step.expect,
  when: Object.entries(step.when).map(([named, allowed]) => {
    const at = steps.findIndex(({ name }) => name === named);
    return { of: at === -1 ? null : keyAt(at), named, allowed };
  }),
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

/** The name of a step as it is sent. @param {Pick<TypedStep, 'name'>} step */
const nameOf = ({ name }) => name.trim();

/** What the step of a condition is called now. @param {readonly TypedStep[]} steps @param {Condition} condition */
const namedBy = (steps, { of, named }) => {
  const step = steps.find(({ key }) => key === of);
  return step === undefined ? named : nameOf(step);
};

/**
 * What leads to a step, by the names of the steps. Two steps can have one name while the person types it: the
 * outcomes of both are told under it then.
 * @param {TypedStep} step
 * @param {readonly TypedStep[]} steps
 * @returns {Readonly<Record<string, readonly string[]>>}
 */
const ledBy = ({ when }, steps) => {
  const led = when.filter(({ allowed }) => allowed.length > 0).map((one) => ({ name: namedBy(steps, one), allowed: one.allowed }));
  return Object.fromEntries(led.map(({ name }) => [name, [...new Set(led.filter((one) => one.name === name).flatMap(({ allowed }) => allowed))]]));
};

/**
 * A step as the machine is told it, with what its kind has and nothing else. `was` is its place among the steps of
 * the text they are put into, by which the machine finds it there under another name; a new one has none.
 * @param {TypedStep} step
 * @param {readonly TypedStep[]} steps
 */
const wantedStep = (step, steps) => {
  const { was, does, instructions, question, hasOwn, run, expect, whenChanged, attempts, beside } = step;
  const own = does === 'checks' && hasOwn;
  const judges = does === 'checks' || does === 'review';
  const outcomes = outcomesOf(step);
  const when = ledBy(step, steps);
  const files = own ? parts(whenChanged, '\n') : [];
  return {
    name: nameOf(step),
    does,
    ...((does === 'work' || does === 'answer') && instructions.trim() !== '' ? { instructions } : {}),
    ...(does === 'decision' ? { question: question.trim() } : {}),
    ...(outcomes.length > 0 ? { outcomes } : {}),
    ...(own ? { run: run.map((one) => ({ name: one.name.trim(), command: one.command, ...(one.on === null ? {} : { on: one.on }) })) } : {}),
    ...(own && expect !== 'pass' ? { expect } : {}),
    ...(Object.keys(when).length > 0 ? { when } : {}),
    ...(files.length > 0 ? { when_changed: files } : {}),
    ...(judges && attempts.trim() !== '' && isCount(attempts) ? { attempts: Number(attempts) } : {}),
    ...((own || does === 'review') && beside ? { beside } : {}),
    ...(was === null ? {} : { was }),
  };
};

/** What a description is to say. @param {{ typed: Typed }} form @returns {Readonly<Record<string, unknown>>} */
export const wantedOf = ({ typed: { as, text, of, title, steps } }) => (as === 'text' ? { text } : { steps: { of, title: title.trim(), steps: steps.map((step) => wantedStep(step, steps)) } });

/** What is supposed of a run. @param {Typed} typed */
export const supposedOf = ({ outcomes, changed }) => {
  const files = parts(changed, '\n');
  return { outcomes, changed: files.length === 0 ? null : files };
};

/** What of a step the machine could not read, or would take for something else. @param {TypedStep} step @returns {Fault | null} */
const faultOf = ({ does, hasOwn, run, attempts }) => {
  // To the machine a step of checks without commands is one that the required checks judge.
  if (does === 'checks' && hasOwn && run.length === 0) {
    return 'run';
  }
  return (does === 'checks' || does === 'review') && !isCount(attempts) ? 'attempts' : null;
};

/**
 * Why a form cannot be sent: the first field that cannot be so.
 * @param {{ typed: Typed }} form
 * @returns {{ place: string, step: string, field: Fault } | null} `step` as the person knows it: its name, or its number while it has none
 */
export const stopOf = ({ typed: { as, steps } }) => (as === 'text' ? [] : steps).flatMap((step, at) => {
  const field = faultOf(step);
  return field === null ? [] : [{ place: `steps.${step.key}.${field}`, step: step.name.trim() || String(at + 1), field }];
})[0] ?? null;

/** The same with the field in sight that keeps it from being sent. @param {Typed} typed @returns {Typed} */
export const withStopSeen = (typed) => (stopOf({ typed }) === null ? typed : { ...typed, view: 'steps' });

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
 * the draft; `null` where it read none that can be shown so, or where what is typed cannot be sent as it is.
 * @param {Typed} typed
 * @param {View} view
 * @param {Read | null} looked what the draft is, `null` while that is not known
 * @returns {Typed | null}
 */
export function seenAs(typed, view, looked) {
  if (view === 'graph' || view === typed.as) {
    return { ...typed, view };
  }
  if (looked === null || stopOf({ typed }) !== null) {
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
export const withStep = (typed, key, fields) => ({ ...typed, steps: typed.steps.map((step) => (step.key === key ? { ...step, ...fields } : step)) });

/** A step more, last. @param {Typed} typed @param {string} does @returns {Typed} */
export const withNewStep = (typed, does) => ({
  ...typed,
  steps: withLast(typed.steps, {
    was: null, name: '', does, instructions: '', question: '', outcomes: '', hasOwn: false, run: [], expect: 'pass', when: [], whenChanged: '', attempts: '', beside: false,
  }),
});

/** The steps without one, whose name stays in the conditions of the others. @param {Typed} typed @param {string} key @returns {Typed} */
export const withoutStep = (typed, key) => ({
  ...typed,
  steps: typed.steps.filter((step) => step.key !== key).map((step) => ({
    ...step,
    when: step.when.map((one) => (one.of === key ? { ...one, of: null, named: namedBy(typed.steps, one) } : one)),
  })),
});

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

/** A step that a condition is about. @typedef {Pick<Condition, 'of' | 'named'>} Earlier */

/** Whether a condition is about a step: one that is known by a name alone is about whichever step has it now. @param {Condition} condition @param {Earlier} earlier */
const isAbout = (condition, { of, named }) => (condition.of === null ? condition.named === named : condition.of === of);

/** Whether a step is taken after an outcome of an earlier one. @param {Typed} typed @param {string} key @param {Earlier} earlier @param {string} outcome @param {boolean} isAllowed @returns {Typed} */
export const withCondition = (typed, key, { of, named }, outcome, isAllowed) => {
  const when = (typed.steps.find((step) => step.key === key)?.when ?? [])
    .map((one) => (isAbout(one, { of, named }) ? { ...one, allowed: one.allowed.filter((other) => other !== outcome) } : one));
  if (!isAllowed) {
    return withStep(typed, key, { when });
  }
  const at = when.findIndex((one) => isAbout(one, { of, named }));
  return withStep(typed, key, {
    when: at === -1
      ? [...when, { of, named, allowed: [outcome] }]
      : when.map((one, index) => (index === at ? { ...one, allowed: [...one.allowed, outcome] } : one)),
  });
};

/** What a step is supposed to come to, nothing where that is empty. @param {Typed} typed @param {string} named @param {string} outcome @returns {Typed} */
export const withSupposed = (typed, named, outcome) => {
  const { [named]: _, ...others } = typed.outcomes;
  return { ...typed, outcomes: outcome === '' ? others : { ...others, [named]: outcome } };
};

/** The commands of a step, changed. @param {Typed} typed @param {string} key @param {(run: readonly TypedCommand[]) => readonly TypedCommand[]} change @returns {Typed} */
const withRun = (typed, key, change) => withStep(typed, key, { run: change(typed.steps.find((step) => step.key === key)?.run ?? []) });

/** A command more. @param {Typed} typed @param {string} key @returns {Typed} */
export const withNewCommand = (typed, key) => withRun(typed, key, (run) => withLast(run, { was: null, name: '', command: '', on: null }));

/** @param {Typed} typed @param {string} key @param {string} row @param {Partial<Pick<TypedCommand, 'name' | 'command'>>} words @returns {Typed} */
export const withCommand = (typed, key, row, words) => withRun(typed, key, (run) => run.map((one) => (one.key === row ? { ...one, ...words } : one)));

/** @param {Typed} typed @param {string} key @param {string} row @returns {Typed} */
export const withoutCommand = (typed, key, row) => withRun(typed, key, (run) => run.filter((one) => one.key !== row));

/**
 * What a step can be taken after: each outcome of the steps before it, and what its conditions name besides, which
 * no step before it comes to.
 * @param {Typed} typed
 * @param {string} key
 * @returns {readonly (Earlier & { outcome: string, isThere: boolean, isAllowed: boolean })[]}
 */
export function conditionsOf({ steps }, key) {
  const at = steps.findIndex((step) => step.key === key);
  const when = steps[at]?.when ?? [];
  const before = steps.slice(0, at).flatMap((step) => outcomesOf(step).map((outcome) => ({ of: step.key, named: nameOf(step), outcome })));
  return [
    ...before.map((one) => ({ ...one, isThere: true, isAllowed: when.some((condition) => isAbout(condition, one) && condition.allowed.includes(one.outcome)) })),
    ...when.flatMap((condition) => condition.allowed
      .filter((outcome) => !before.some((one) => isAbout(condition, one) && one.outcome === outcome))
      .map((outcome) => ({ of: condition.of, named: namedBy(steps, condition), outcome, isThere: false, isAllowed: true }))),
  ];
}
