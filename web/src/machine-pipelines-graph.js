// @ts-check
/**
 * A pipeline drawn from the top down: its steps in order, those that judge at the same time side by side, and how a
 * run ends. What the person supposes of a run shows which of the steps it takes.
 */

import { Field } from './kanban-form-parts.js';
import { idAt } from './machine-setup-fields.js';
import { ENDS, PASSAGES, becauseSaid, kindName, ledBy } from './machine-pipelines-words.js';
import { withSupposed } from './machine-pipelines-form.js';
import { h } from './preact.js';
import { tr, trAnyOf, trList } from './translate.js';

/** @typedef {import('./machine-pipelines.js').Plan} Plan */
/** @typedef {import('./machine-pipelines.js').Step} Step */
/** @typedef {import('./machine-pipelines.js').Tried} Tried */
/** @typedef {import('./machine-pipelines-form.js').Typed} Typed */

/** What the graph is drawn from. @typedef {{ id: string, typed: Typed, type: (change: (typed: Typed) => Typed) => void }} Drawn */

/** The steps, those together that judge at the same time. @param {readonly Step[]} steps */
const together = (steps) => steps.reduce((rows, step) => {
  const last = rows.at(-1);
  return step.beside && last !== undefined ? [...rows.slice(0, -1), [...last, step]] : [...rows, [step]];
}, /** @type {readonly (readonly Step[])[]} */ ([]));

/** What a step is about, in one line of its own words. @param {Step} step */
const gist = ({ does, instructions, question, run }) => {
  if (does === 'checks') {
    return run.length === 0 ? tr('The required checks') : trList(run.map(({ name }) => name));
  }
  return does === 'decision' ? question : instructions;
};

/** @param {{ drawn: Drawn, step: Step, tried: Tried | null }} props */
const Node = ({ drawn: { id, typed, type }, step, tried }) => {
  const { name, does, outcomes, expect, whenChanged, attempts } = step;
  const says = gist(step);
  const because = tried === null || tried.passage === 'taken' ? null : becauseSaid(tried);
  const conditions = [
    ...ledBy(step),
    ...(whenChanged.length === 0 ? [] : [tr('When a file changed that fits {patterns}', { patterns: trAnyOf(whenChanged) })]),
  ];
  return h(
    'div',
    { class: `pipe__node pipe__node--${tried?.passage ?? 'not_known'}` },
    h('p', { class: 'pipe__head' }, h('b', { class: 'mono' }, name), h('span', { class: 'dim' }, kindName(does)), tried === null ? null : h('span', { class: `tag${tried.passage === 'taken' ? ' tag--review' : ''}` }, PASSAGES[tried.passage])),
    says === null ? null : h('p', { class: 'pipe__says' }, says),
    expect === 'fail' ? h('p', { class: 'hint' }, tr('Each command has to fail.')) : null,
    conditions.map((line) => h('p', { key: line, class: 'hint' }, line)),
    attempts === null ? null : h('p', { class: 'hint' }, tr('May refuse the work this many times: {count}.', { count: String(attempts) })),
    because === null ? null : h('p', { class: 'hint' }, because),
    outcomes.length === 0 ? null : h(Field, {
      id: idAt({ id }, `supposed.${name}`),
      label: tr('Suppose {step} comes to', { step: name }),
      children: h('select', {
        class: 'input',
        id: idAt({ id }, `supposed.${name}`),
        onInput: (/** @type {Event} */ { currentTarget }) => {
          if (currentTarget instanceof HTMLSelectElement) {
            const { value } = currentTarget;
            type((now) => withSupposed(now, name, value));
          }
        },
      }, ['', ...outcomes].map((one) => h('option', { key: one, value: one, selected: one === (typed.outcomes[name] ?? '') }, one === '' ? tr('nothing yet') : one))),
    }),
  );
};

/** Every way of a run. @param {{ plan: Plan }} props */
const Ways = ({ plan: { ways } }) => h(
  'details',
  { class: 'setup__profile pipe__fold' },
  h('summary', {}, h('span', { class: 'setup__line' }, h('b', {}, tr('Every way of a run')), h('span', {}, String(ways.length)))),
  h('ol', { class: 'setup__inside pipe__ways' }, ways.map(({ outcomes, steps, ends }) => {
    const led = Object.entries(outcomes).map(([step, outcome]) => `${step}: ${outcome}`).join(', ');
    return h('li', { key: `${led} ${steps.join(' ')}` }, led === '' ? null : h('b', {}, led), h('span', { class: 'mono' }, steps.join(' → ')), h('span', { class: 'dim' }, ENDS[ends]));
  })),
);

/**
 * @param {{ drawn: Drawn, plan: Plan, tried: import('./machine-pipelines.js').Looked['tried'] }} props `tried` is the way of a run that what is
 *   supposed leads along, `null` while that is not known
 */
export const Graph = ({ drawn, plan, tried }) => {
  const { id, typed, type } = drawn;
  const files = idAt({ id }, 'supposed-files');
  return [
    h('ol', { key: 'graph', class: 'pipe', 'aria-label': tr('The steps, in order') }, together(plan.steps).map((row) => h(
      'li',
      { key: row.map(({ name }) => name).join(' '), class: 'pipe__row' },
      row.length === 1 ? null : h('p', { class: 'hint pipe__both' }, tr('At the same time')),
      h('div', { class: 'pipe__beside' }, row.map((step) => h(Node, { key: step.name, drawn, step, tried: tried?.steps.find(({ name }) => name === step.name) ?? null }))),
    )), h('li', { key: '.end', class: 'pipe__row' }, h('div', { class: 'pipe__node pipe__node--end' }, h('p', {}, tr('The run ends with: {end}', { end: tried === null || tried.ends === null ? tr('not known yet') : ENDS[tried.ends] }))))),
    plan.steps.some(({ whenChanged }) => whenChanged.length > 0) ? h(Field, {
      key: 'files',
      id: files,
      label: tr('Suppose the work changes these files'),
      hint: tr('One path on each line, such as web/app.js. Leave it empty while you suppose nothing.'),
      children: h('textarea', {
        class: 'textarea mono',
        id: files,
        rows: 2,
        'aria-describedby': `${files}-hint`,
        spellcheck: false,
        value: typed.changed,
        onInput: (/** @type {Event} */ { currentTarget }) => {
          if (currentTarget instanceof HTMLTextAreaElement) {
            const { value } = currentTarget;
            type((now) => ({ ...now, changed: value }));
          }
        },
      }),
    }) : null,
    h(Ways, { key: 'ways', plan }),
  ];
};
