// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { asksNothing, conditionsOf, formOf, seenAs, stopOf, typedOf, wantedOf, withCondition, withNewCommand, withNewStep, withStep, withStepMoved, withoutCommand, withoutStep } from '../src/machine-pipelines-form.js';
import { parseDescriptionAnswer } from '../src/machine-pipelines.js';
import { described, fits, step } from './machine-pipelines-sample.js';

/** A form of a description. @param {object} [over] */
const form = (over) => {
  const answer = parseDescriptionAnswer({ pipelines: { stands: described(over) } });
  assert.equal(answer.kind, 'stands');
  return formOf(answer.standing);
};

/** The steps that a form asks for. @param {import('../src/machine-pipelines-form.js').Typed} typed */
const steps = (typed) => /** @type {{ steps: { steps: Record<string, unknown>[] } }} */ (wantedOf({ typed })).steps.steps;

const WHOLE = [
  step('plan', 'answer', { instructions: 'Say how.', outcomes: ['small', 'large'] }),
  step('ask', 'decision', { question: 'Go on?', outcomes: ['yes', 'no'] }),
  step('build', 'work', { instructions: 'Do it.', when: { ask: ['yes'] } }),
  step('quick', 'checks', { run: [{ name: 'unit', command: './check unit', on: 'php' }], expect: 'fail', when_changed: ['web/**', 'src/**'], attempts: 3 }),
  step('read', 'review', { beside: true, attempts: 2 }),
];

test('a description that nobody changed asks for the same steps, and for nothing', () => {
  const whole = form({ reads: fits(WHOLE) });
  assert.deepEqual(steps(whole.typed), WHOLE.map((one, was) => ({ ...one, was })));
  assert.equal(asksNothing(whole), true);
});

test('each step says which one of the text it was, wherever it stands now and whatever it is called, and a new one says none', () => {
  const { typed } = form();
  const changed = withNewStep(withStepMoved(withStep(typed, 'r2', { name: 'repair' }), 'r3', -1), 'review');
  assert.deepEqual(steps(changed).map(({ name, was }) => [name, was]), [['triage', 0], ['checks', 2], ['repair', 1], ['', undefined]]);
});

test('a step that became another kind asks for nothing of the one it was', () => {
  const { typed } = form({ reads: fits(WHOLE) });
  assert.deepEqual(steps(withStep(typed, 'r4', { does: 'work' }))[3], { name: 'quick', does: 'work', was: 3 });
  assert.deepEqual(steps(withStep(typed, 'r4', { hasOwn: false }))[3], { name: 'quick', does: 'checks', attempts: 3, was: 3 });
});

/** What leads to each step. @param {import('../src/machine-pipelines-form.js').Typed} typed */
const conditions = (typed) => steps(typed).map(({ when }) => when);

test('the conditions of later steps follow a step to its new name, also while that is for a moment the name of another step', () => {
  const sized = form({
    reads: fits([
      step('size', 'answer', { outcomes: ['small', 'large'] }),
      step('size2', 'answer', { outcomes: ['small', 'large'] }),
      step('build', 'work', { when: { size: ['small'] } }),
      step('split', 'work', { when: { size2: ['large'] } }),
    ]),
  }).typed;
  const renamed = ['size', 'siz', 'sort '].reduce((typed, name) => withStep(typed, 'r2', { name }), sized);
  assert.deepEqual(conditions(renamed), [undefined, undefined, { size: ['small'] }, { sort: ['large'] }]);
  assert.equal(steps(renamed)[1]?.name, 'sort');
});

test('a condition that leads nowhere stays in sight until it is taken away, and leads from a step that gets its name', () => {
  const { typed } = form();
  assert.deepEqual(conditionsOf(withStep(typed, 'r1', { outcomes: 'defect, question' }), 'r2'), [
    { of: 'r1', named: 'triage', outcome: 'defect', isThere: true, isAllowed: false },
    { of: 'r1', named: 'triage', outcome: 'question', isThere: true, isAllowed: false },
    { of: 'r1', named: 'triage', outcome: 'bug', isThere: false, isAllowed: true },
  ]);
  const without = withoutStep(typed, 'r1');
  const [lost, ...others] = conditionsOf(without, 'r2');
  assert.deepEqual([lost, others], [{ of: null, named: 'triage', outcome: 'bug', isThere: false, isAllowed: true }, []]);
  assert.ok(lost);
  assert.deepEqual(conditions(withCondition(without, 'r2', lost, 'bug', false)), [undefined, { triage: ['bug'] }]);

  const again = withStepMoved(withStepMoved(withStep(withNewStep(without, 'answer'), 'r4', { name: 'triage', outcomes: 'bug, question' }), 'r4', -1), 'r4', -1);
  const [bug] = conditionsOf(again, 'r2');
  assert.deepEqual(bug, { of: 'r4', named: 'triage', outcome: 'bug', isThere: true, isAllowed: true });
  assert.ok(bug);
  assert.deepEqual(conditions(withCondition(again, 'r2', bug, 'bug', false)), [undefined, undefined, { triage: ['bug'] }]);
  assert.deepEqual(conditions(withCondition(again, 'r2', bug, 'question', true))[1], { triage: ['bug', 'question'] });
});

test('a number of attempts that is none stops the form, and is not taken for no change', () => {
  const whole = form();
  const typed = withStep(whole.typed, 'r3', { attempts: 'many' });
  assert.deepEqual(stopOf({ typed }), { place: 'steps.r3.attempts', step: 'checks', field: 'attempts' });
  assert.equal(asksNothing({ ...whole, typed }), false);
});

test('a step whose own commands are all removed stops the form, and is not shown as the text of another step', () => {
  const { typed, standing } = form({ reads: fits(WHOLE) });
  const none = withoutCommand(typed, 'r4', 'r1');
  assert.deepEqual(stopOf({ typed: none }), { place: 'steps.r4.run', step: 'quick', field: 'run' });
  assert.equal(seenAs(none, 'text', standing), null);
  assert.equal(stopOf({ typed: withNewCommand(none, 'r4') }), null);
  assert.equal(stopOf({ typed: withStep(none, 'r4', { hasOwn: false }) }), null);
});

test('what the machine read of a draft is what goes on as text, and as steps where a run can follow it', () => {
  const { typed } = form();
  const more = withNewStep(typed, 'review');
  const { standing } = form({ text: 'as the machine writes it', reads: fits(WHOLE) });
  assert.equal(seenAs(more, 'text', null), null);
  const text = seenAs(more, 'text', standing);
  assert.deepEqual(text === null ? null : wantedOf({ typed: text }), { text: 'as the machine writes it' });
  assert.ok(text);
  assert.equal(seenAs(text, 'steps', { text: 'title', reads: { plan: null, unfit: 'it has no steps' } }), null);
  const back = seenAs(text, 'steps', standing);
  assert.ok(back);
  assert.deepEqual(wantedOf({ typed: back }), wantedOf({ typed: typedOf(standing) }));
});
