// @ts-check
/** What the runs of a machine publish: what a pull request looks like, the branches, and the steps to it. */

import { Group, Notes, PickSpot, TextSpot, TickSpot, idAt, told } from './machine-setup-fields.js';
import { leftWithout, typedWith, withBranch } from './machine-setup-form.js';
import { TEMPLATES } from './machine-setup-words.js';
import { h } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./machine-setup-fields.js').Filling} Filling */
/** @typedef {import('./machine-setup.js').Template} Template */

/** @param {string} value @returns {value is Template} */
const isTemplate = (value) => Object.hasOwn(TEMPLATES, value);

/** The person's own template. @param {{ filling: Filling }} props */
const OwnTemplate = ({ filling }) => {
  const { form: { typed: { own } }, type } = filling;
  const place = 'pull_request.own_template';
  const id = idAt(filling, place);
  return own === null
    ? h(
      'div',
      { class: 'field', id, role: 'group', 'aria-label': tr('My template'), tabIndex: -1 },
      h('p', { class: 'hint' }, tr('The file of your template holds a text yw cannot read, so it is changed on the machine alone.')),
      h(Notes, { filling, place }),
    )
    : h(
      'div',
      { class: 'field' },
      h('label', { for: id }, tr('My template')),
      h('textarea', {
        ...told(filling, place, true),
        class: 'textarea setup__template',
        spellcheck: false,
        value: own,
        onInput: (/** @type {Event} */ { currentTarget }) => {
          if (currentTarget instanceof HTMLTextAreaElement) {
            const { value } = currentTarget;
            type((now) => typedWith(now, { own: value }));
          }
        },
      }),
      h('p', { class: 'hint', id: `${id}-hint` }, tr('Markdown with the headings to fill, kept on the machine in .git/yw/pull_request.md.')),
      h(Notes, { filling, place }),
    );
};

/** What a pull request looks like. @param {{ filling: Filling }} props */
export const PullRequests = ({ filling }) => {
  const { form, type } = filling;
  const { typed, standing: { setup } } = form;
  const stopped = leftWithout(form);
  const isUnread = setup.own === null && setup.template !== 'own';
  return h(
    Group,
    { title: tr('Pull requests') },
    h(TickSpot, {
      filling,
      place: 'pull_request.describe',
      label: tr('Tell why the change is made and what it brings'),
      hint: tr('The title of the item and the agent’s account of the work go into the pull request and its commits.'),
      ticked: typed.describes,
      tick: (describes) => type((now) => typedWith(now, { describes })),
    }),
    h('p', { class: 'form-stops', role: 'status' }, stopped.length === 0
      ? null
      : tr('The pull requests of these runs have such a text, and the runs do not go on without it: {runs}.', { runs: stopped.join(', ') })),
    h(PickSpot, {
      filling,
      place: 'pull_request.template',
      label: tr('Template of that text'),
      hint: typed.describes ? undefined : tr('A template is filled by that text, so tick the box above first.'),
      value: typed.template,
      options: Object.entries(TEMPLATES).map(([value, label]) => ({ value, label, disabled: value === 'own' && isUnread })),
      disabled: !typed.describes,
      pick: (template) => {
        if (isTemplate(template)) {
          type((now) => typedWith(now, { template }));
        }
      },
    }),
    typed.template === 'own' ? h(OwnTemplate, { filling }) : null,
    h(TickSpot, {
      filling,
      place: 'pull_request.draft',
      label: tr('Open it as a draft'),
      hint: tr('You mark it ready yourself.'),
      ticked: typed.drafts,
      tick: (drafts) => type((now) => typedWith(now, { drafts })),
    }),
  );
};

/** Where a branch lies, as the hint of its field. @param {string | null} remote */
const where = (remote) => (remote === null
  ? tr('A branch of the checkout itself, on no remote.')
  : tr('On the remote {remote}, which only the file changes.', { remote }));

/** The base that only the file can change, beside the branch that was typed before it was so. @param {{ filling: Filling }} props */
const FixedBase = ({ filling }) => {
  const { base } = filling.form.typed;
  return base.kind === 'branch'
    ? [h('p', { class: 'hint', key: 'typed' }, tr('You typed {branch} as the branch that the work begins from.', { branch: base.branch })), h(Notes, { filling, place: 'base', key: 'notes' })]
    : h('p', { class: 'hint' }, tr('What the work begins from is written in the file in a way that only the file can change.'));
};

/** The branches of the runs. @param {{ filling: Filling }} props */
export const Branches = ({ filling }) => {
  const { form: { typed, standing: { setup: { base } } }, type } = filling;
  return h(
    Group,
    { title: tr('Branches') },
    typed.base.kind === 'branch' && base.kind === 'branch'
      ? h(TextSpot, {
        filling,
        place: 'base',
        label: tr('Work begins from'),
        hint: `${where(base.remote)} ${tr('Pull requests go into it.')}`,
        value: typed.base.branch,
        type: (next) => type((now) => withBranch(now, next)),
      })
      : h(FixedBase, { filling }),
    h(TextSpot, {
      filling,
      place: 'branch_prefix',
      label: tr('Branches of runs begin with'),
      placeholder: tr('Your handle'),
      value: typed.prefix,
      type: (prefix) => type((now) => typedWith(now, { prefix })),
    }),
  );
};

/** The steps of a run. @param {{ filling: Filling }} props */
export const Steps = ({ filling }) => {
  const { form: { typed: { pipeline }, standing: { pipelines } }, type } = filling;
  return h(
    Group,
    { title: tr('Pipeline') },
    pipeline === null
      ? h('p', { class: 'hint' }, tr('What the file says of pipelines cannot be used. On the machine, yw run pipelines says why.'))
      : h(PickSpot, {
        filling,
        place: 'pipeline',
        label: tr('Steps of a run'),
        hint: tr('For an item that no label leads to another pipeline.'),
        value: pipeline,
        options: pipelines.map(({ name, title }) => ({ value: name, label: title === name ? name : `${title} (${name})` })),
        lost: (name) => tr('{name}, which no run can follow', { name }),
        pick: (next) => type((now) => typedWith(now, { pipeline: next })),
      }),
  );
};
