// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { asksNothing, conditionsOf, formOf, seenAs, stopOf, typedOf, wantedOf, withNewStep, withStep } from '../src/machine-pipelines-form.js';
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
  step('quick', 'checks', { run: [{ name: 'unit', command: './check unit' }], expect: 'fail', when_changed: ['web/**', 'src/**'], attempts: 3 }),
  step('read', 'review', { beside: true, attempts: 2 }),
];

test('a description that nobody changed asks for the same steps, and for nothing', () => {
  const whole = form({ reads: fits(WHOLE) });
  assert.deepEqual(steps(whole.typed), WHOLE);
  assert.equal(asksNothing(whole), true);
});

test('a step that became another kind asks for nothing of the one it was', () => {
  const { typed } = form({ reads: fits(WHOLE) });
  assert.deepEqual(steps(withStep(typed, 'r4', { does: 'work' }))[3], { name: 'quick', does: 'work' });
  assert.deepEqual(steps(withStep(typed, 'r4', { hasOwn: false }))[3], { name: 'quick', does: 'checks', attempts: 3 });
});

test('the conditions of later steps follow a step to its new name, and one that leads nowhere stays in sight', () => {
  const { typed } = form();
  const renamed = withStep(typed, 'r1', { name: 'sort' });
  assert.deepEqual(steps(renamed).map(({ when }) => when), [undefined, { sort: ['bug'] }, { sort: ['bug'] }]);
  const without = withStep(typed, 'r1', { outcomes: 'defect, question' });
  assert.deepEqual(conditionsOf(without, 'r2'), [
    { named: 'triage', outcome: 'defect', isThere: true, isAllowed: false },
    { named: 'triage', outcome: 'question', isThere: true, isAllowed: false },
    { named: 'triage', outcome: 'bug', isThere: false, isAllowed: true },
  ]);
});

test('a number of attempts that is none stops the form, and is not taken for no change', () => {
  const whole = form();
  const typed = withStep(whole.typed, 'r3', { attempts: 'many' });
  assert.deepEqual(stopOf({ typed }), { place: 'steps.r3.attempts', field: 'attempts' });
  assert.equal(asksNothing({ ...whole, typed }), false);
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
