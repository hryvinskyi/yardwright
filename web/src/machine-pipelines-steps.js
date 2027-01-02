// @ts-check
/** The steps of a pipeline as fields: each with what its kind has, put in order, added and removed. */

import { AddRow, RowButton, afterRow, useNextFocus } from './machine-rows-view.js';
import { Fold } from './machine-fold.js';
import { Field } from './kanban-form-parts.js';
import { Notes, PickSpot, TextBox, TextSpot, TickSpot, idAt, told } from './machine-setup-fields.js';
import { conditionsOf, withCommand, withCondition, withNewCommand, withNewStep, withStep, withStepMoved, withoutCommand, withoutStep } from './machine-pipelines-form.js';
import { kindName, kindSays } from './machine-pipelines-words.js';
import { KINDS } from './machine-pipelines.js';
import { h } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./machine-pipelines-form.js').Typed} Typed */
/** @typedef {import('./machine-pipelines-form.js').TypedStep} TypedStep */

/** @typedef {import('./machine-setup-fields.js').Beside & { typed: Typed, standing: unknown, type: (change: (typed: Typed) => Typed) => void }} Filling */

/** The most steps of a pipeline. */
const MOST_STEPS = 12;

/** @param {{ filling: Filling, step: TypedStep, field: 'instructions' | 'whenChanged', label: string, hint: string, isMono?: boolean }} props */
const LongSpot = ({ filling, step, field, label, hint, isMono = false }) => {
  const place = `steps.${step.key}.${field}`;
  return h(Field, {
    id: idAt(filling, place),
    label,
    hint,
    children: h('div', { class: 'setup__words' }, h(TextBox, {
      filling, place, hinted: true, value: step[field], isLong: true, isMono, type: (value) => filling.type((typed) => withStep(typed, step.key, { [field]: value })),
    })),
  });
};

/** The commands of a step. @param {{ filling: Filling, step: TypedStep, goTo: (places: readonly string[]) => void }} props */
const OwnCommands = ({ filling, step: { key, run }, goTo }) => {
  const list = `steps.${key}.run`;
  const { id, 'aria-describedby': notes } = told(filling, list);
  // It can take the focus, which goes to what was refused.
  return h(
    'div',
    { key: 'run', class: 'setup__part', role: 'group', 'aria-label': tr('Commands of this step'), 'aria-describedby': notes, id, tabIndex: -1 },
    h('ol', { key: 'rows', class: 'setup__rows' }, run.map((one, at) => {
      const place = `${list}.${one.key}`;
      const called = one.name.trim() === '' ? tr('row {at}', { at: at + 1 }) : one.name;
      return h(
        'li',
        { key: one.key, class: 'setup__row' },
        h(
          'div',
          { class: 'setup__words' },
          h(TextBox, {
            key: 'name', filling, place: `${place}.name`, named: { 'aria-label': tr('Name of row {at}', { at: at + 1 }) }, placeholder: tr('Name'), value: one.name, isLong: false, isMono: false,
            type: (value) => filling.type((typed) => withCommand(typed, key, one.key, { name: value })),
          }),
          h(TextBox, {
            key: 'command', filling, place: `${place}.command`, named: { 'aria-label': tr('{label} of row {at}', { label: tr('Command'), at: at + 1 }) }, placeholder: tr('Command'), value: one.command, isLong: true, isMono: true,
            type: (value) => filling.type((typed) => withCommand(typed, key, one.key, { command: value })),
          }),
          one.on === null ? null : h('p', { key: 'on', class: 'hint' }, tr('Runs on the executor {name}. The text of the pipeline says so.', { name: one.on })),
        ),
        h('div', { class: 'setup__moves' }, h(RowButton, {
          filling, place: `${place}.remove`, icon: 'cross', words: tr('Remove {called}', { called }),
          act: () => {
            goTo(afterRow(list, run, one.key, 'name'));
            filling.type((typed) => withoutCommand(typed, key, one.key));
          },
        })),
      );
    })),
    h(AddRow, {
      key: 'add', filling, list, words: tr('Add a command'), full: null,
      add: () => {
        const next = withNewCommand(filling.typed, key);
        goTo([`${list}.${next.steps.find((step) => step.key === key)?.run.at(-1)?.key ?? ''}.name`]);
        filling.type(() => next);
      },
    }),
    h(Notes, { key: 'notes', filling, place: list }),
  );
};

/** Which outcomes of the steps before it lead to a step. @param {{ filling: Filling, step: TypedStep }} props */
const Conditions = ({ filling, step: { key } }) => {
  const conditions = conditionsOf(filling.typed, key);
  return conditions.length === 0 ? null : h(
    'fieldset',
    { class: 'setup__part' },
    h('legend', { class: 'pipe__legend' }, tr('Only after these outcomes')),
    h('p', { class: 'hint' }, tr('With none ticked every run takes the step.')),
    h('div', { class: 'setup__ticks' }, conditions.map(({ of, named, outcome, isThere, isAllowed }) => h(
      'label',
      { key: `${of ?? `named ${named}`}: ${outcome}`, class: 'check' },
      h('input', {
        type: 'checkbox',
        checked: isAllowed,
        onInput: (/** @type {Event} */ { currentTarget }) => {
          if (currentTarget instanceof HTMLInputElement) {
            const { checked } = currentTarget;
            filling.type((typed) => withCondition(typed, key, { of, named }, outcome, checked));
          }
        },
      }),
      isThere ? `${named}: ${outcome}` : tr('{outcome}, which no step before comes to', { outcome: `${named}: ${outcome}` }),
    ))),
  );
};

/** What judges the work in a step of checks. @param {{ filling: Filling, step: TypedStep, goTo: (places: readonly string[]) => void }} props */
const Judges = ({ filling, step, goTo }) => {
  const { key, hasOwn, expect } = step;
  const place = `steps.${key}`;
  return [
    h(PickSpot, {
      key: 'own', filling, place: `${place}.own`, label: tr('What runs'), value: hasOwn ? 'own' : 'required',
      options: [{ value: 'required', label: tr('The required checks') }, { value: 'own', label: tr('Commands of this step') }],
      pick: (value) => filling.type((typed) => {
        const next = withStep(typed, key, { hasOwn: value === 'own' });
        return value === 'own' && step.run.length === 0 ? withNewCommand(next, key) : next;
      }),
    }),
    hasOwn ? [
      h(OwnCommands, { key: 'run', filling, step, goTo }),
      h(PickSpot, {
        key: 'expect', filling, place: `${place}.expect`, label: tr('How they have to end'), value: expect,
        options: [{ value: 'pass', label: tr('Each succeeds') }, { value: 'fail', label: tr('Each fails, as a new test does before the fix') }],
        pick: (value) => filling.type((typed) => withStep(typed, key, { expect: value })),
      }),
      h(LongSpot, { key: 'files', filling, step, field: 'whenChanged', label: tr('Only when such a file changed'), hint: tr('One pattern on each line, such as web/**. Leave it empty to run them every time.'), isMono: true }),
    ] : null,
  ];
};

/** What a step has besides its name and its kind. @param {{ filling: Filling, step: TypedStep, goTo: (places: readonly string[]) => void }} props */
const OwnFields = ({ filling, step, goTo }) => {
  const { key, does, question, outcomes, attempts, beside, hasOwn } = step;
  const place = `steps.${key}`;
  return [
    does === 'work' || does === 'answer' ? h(LongSpot, {
      key: 'instructions', filling, step, field: 'instructions', label: tr('What the agent is to do'),
      hint: does === 'work' ? tr('Empty means the whole item. Where several steps do work, each says what it is for.') : tr('What to find out, and what to say of it.'),
    }) : null,
    does === 'decision' ? h(TextSpot, { key: 'question', filling, place: `${place}.question`, label: tr('What you are asked'), value: question, type: (value) => filling.type((typed) => withStep(typed, key, { question: value })) }) : null,
    does === 'answer' || does === 'decision' ? h(TextSpot, {
      key: 'outcomes', filling, place: `${place}.outcomes`, label: tr('What it can come to'), placeholder: 'bug, no-bug', value: outcomes,
      hint: does === 'answer' ? tr('2 to 6 words, with commas between them, where later steps depend on the answer. Otherwise leave it empty.') : tr('2 to 4 words, with commas between them. You pick one of them.'),
      type: (value) => filling.type((typed) => withStep(typed, key, { outcomes: value })),
    }) : null,
    does === 'checks' ? h(Judges, { key: 'judges', filling, step, goTo }) : null,
    does === 'checks' || does === 'review' ? h(TextSpot, {
      key: 'attempts', filling, place: `${place}.attempts`, label: tr('How many times it may refuse the work'), hint: tr('1 to 10. Empty leaves it to the run settings.'), value: attempts,
      type: (value) => filling.type((typed) => withStep(typed, key, { attempts: value })),
    }) : null,
    does === 'review' || (does === 'checks' && hasOwn) ? h(TickSpot, {
      key: 'beside', filling, place: `${place}.beside`, label: tr('At the same time as the step before'), ticked: beside,
      tick: (ticked) => filling.type((typed) => withStep(typed, key, { beside: ticked })),
    }) : null,
    h(Conditions, { key: 'when', filling, step }),
  ];
};

/** One step. @param {{ filling: Filling, step: TypedStep, at: number, goTo: (places: readonly string[]) => void }} props */
const StepFields = ({ filling, step, at, goTo }) => {
  const { key, was, name, does } = step;
  const place = `steps.${key}`;
  const { steps } = filling.typed;
  const called = name.trim() === '' ? tr('step {at}', { at: at + 1 }) : name;
  /** @param {'up' | 'down'} way @param {1 | -1} by */
  const move = (way, by) => () => {
    goTo([`${place}.${way}`, `${place}.${way === 'up' ? 'down' : 'up'}`]);
    filling.type((typed) => withStepMoved(typed, key, by));
  };
  return h(
    Fold,
    { filling, place, holds: [place], standing: filling.standing, isNew: was === null, title: `${at + 1}. ${called}`, line: h('span', {}, kindName(does)) },
    h(
      'div',
      { class: 'setup__moves' },
      h(RowButton, { filling, place: `${place}.up`, icon: 'up', words: tr('Move {called} up', { called }), disabled: at === 0, act: move('up', -1) }),
      h(RowButton, { filling, place: `${place}.down`, icon: 'down', words: tr('Move {called} down', { called }), disabled: at === steps.length - 1, act: move('down', 1) }),
      h(RowButton, {
        filling, place: `${place}.remove`, icon: 'cross', words: tr('Remove {called}', { called }),
        act: () => {
          goTo(['steps.add']);
          filling.type((typed) => withoutStep(typed, key));
        },
      }),
    ),
    h(
      'div',
      { class: 'setup__pair' },
      h(TextSpot, { filling, place: `${place}.name`, label: tr('Name'), value: name, type: (value) => filling.type((typed) => withStep(typed, key, { name: value })) }),
      h(PickSpot, {
        filling, place: `${place}.does`, label: tr('What it does'), hint: kindSays(does), value: does, options: KINDS.map((kind) => ({ value: kind, label: kindName(kind) })),
        pick: (value) => filling.type((typed) => withStep(typed, key, { does: value })),
      }),
    ),
    h(OwnFields, { filling, step, goTo }),
  );
};

/** The title and all the steps. @param {{ filling: Filling }} props */
export function Steps({ filling }) {
  const goTo = useNextFocus(filling);
  const { typed: { title, steps }, type } = filling;
  const add = () => {
    const next = withNewStep(filling.typed, steps.length === 0 ? 'work' : 'checks');
    goTo([`steps.${next.steps.at(-1)?.key ?? ''}.name`]);
    type(() => next);
  };
  return [
    h(TextSpot, { key: 'title', filling, place: 'title', label: tr('What the pipeline is for'), value: title, type: (value) => type((typed) => ({ ...typed, title: value })) }),
    h('div', { key: 'steps', class: steps.length === 0 ? '' : 'setup__profiles' }, steps.map((step, at) => h(StepFields, { key: step.key, filling, step, at, goTo }))),
    h(AddRow, { key: 'add', filling, list: 'steps', words: tr('Add a step'), full: steps.length >= MOST_STEPS ? tr('A pipeline has 12 steps at most.') : null, add }),
  ];
}
