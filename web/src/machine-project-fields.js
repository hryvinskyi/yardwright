// @ts-check
/** The parts of the form of a project: the commands that it proposes, the checks a person adds, and what becomes of the file. */

import { withSignsShown } from './hidden-signs.js';
import { BOUNDS } from './machine-commands-form.js';
import { WORDS } from './machine-commands-words.js';
import { Fold } from './machine-fold.js';
import { asked, isAsked, isLeftOut, isOpen, linesOf, unmetOf, withCheck, withCheckWords, withCommand, withTick, withoutCheck } from './machine-project-form.js';
import { baseSaid, componentSaid, folderSaid, leftSaid, missingIn, questionSaid, savedSaid, saidBy, scriptSaid } from './machine-project-words.js';
import { AddRow, RowButton, afterRow, useNextFocus } from './machine-rows-view.js';
import { Group, Notes, TextBox, idAt, told } from './machine-setup-fields.js';
import { h } from './preact.js';
import { tr, trCount } from './translate.js';

/** @typedef {import('./preact.js').ComponentChildren} Children */
/** @typedef {import('./machine-commands.js').Part} Part */
/** @typedef {import('./machine-commands-form.js').TypedRow} TypedRow */
/** @typedef {import('./machine-project-form.js').Typed} Typed */
/** @typedef {ReturnType<typeof asked>[number]} Asked */

/**
 * The form of a project, as it is filled.
 * @typedef {import('./machine-setup-fields.js').Beside & {
 *   form: import('./machine-project-form.js').ProjectForm,
 *   type: (change: (typed: Typed) => Typed) => void,
 * }} Filling
 */

/** A text that a machine executes, with every sign in sight. @param {{ text: string, class?: string }} props */
const Code = ({ text, class: kind = '' }) => h('code', { class: `mono ${kind}`.trim() }, withSignsShown(text));

/** The commands of a proposal that the project does not decide between: a press takes one. @param {{ filling: Filling, one: Asked }} props */
const Commands = ({ filling, one: { proposal, choice } }) => h(
  'div',
  { class: 'offered__any', role: 'group', 'aria-label': tr('Commands for {name}', { name: proposal.row }) },
  h('p', { class: 'hint' }, tr('The project does not say which. Take:')),
  proposal.commands.map(({ text }) => h('button', {
    key: text,
    type: 'button',
    class: 'btn btn--small mono',
    'aria-pressed': choice.isTaken && choice.text === text ? 'true' : 'false',
    onClick: () => filling.type((typed) => withCommand(typed, proposal, text)),
  }, withSignsShown(text))),
);

/** What becomes of what a row runs now. @param {Asked} one */
const nowSaid = ({ proposal: { stands }, choice: { isTaken } }) => {
  if (isTaken) {
    return tr('In place of:');
  }
  return stands === 'yours' ? tr('Your own command stays unless you tick this:') : tr('What runs now stays unless you tick this:');
};

/** What the row of a proposal runs now, where that is something else. @param {{ one: Asked }} props */
const Now = ({ one }) => {
  const { proposal: { now }, choice: { isTaken, text } } = one;
  return now === null || (isTaken && text === now) ? null : h('p', {}, nowSaid(one), ' ', h(Code, { text: now }));
};

/** A proposal. @param {{ filling: Filling, one: Asked, inPart?: boolean }} props `inPart` is whether it stands among those of its part, whose title says which that is */
const Proposed = ({ filling, one, inPart = true }) => {
  const { proposal, choice: { isTaken, text }, place } = one;
  const { id, root, kind, part, row, commands, runs } = proposal;
  const says = `${idAt(filling, place)}-says`;
  return h(
    'li',
    { class: 'offered__one' },
    h(
      'label',
      { class: 'check' },
      h('input', {
        type: 'checkbox',
        checked: isTaken,
        'aria-describedby': says,
        onInput: (/** @type {Event} */ { currentTarget }) => {
          if (currentTarget instanceof HTMLInputElement) {
            const { checked } = currentTarget;
            filling.type((typed) => withTick(typed, id, checked));
          }
        },
      }),
      h('span', {}, h('b', {}, withSignsShown(row)), ' ', h('span', { class: 'dim' }, [inPart ? null : WORDS[part].title, folderSaid(root), kind].filter((said) => said !== null).join(' · '))),
    ),
    h(
      'div',
      { class: 'offered__inside' },
      isOpen(proposal) ? h(Commands, { filling, one }) : null,
      isTaken ? h('div', { class: 'setup__words' }, h(TextBox, {
        filling,
        place,
        named: { 'aria-label': tr('Command for {name}', { name: row }) },
        placeholder: tr('Command'),
        value: text,
        isLong: true,
        isMono: true,
        type: (value) => filling.type((typed) => withCommand(typed, proposal, value)),
      })) : null,
      isTaken || isOpen(proposal) ? null : h(Code, { text: commands[0]?.text ?? '', class: 'offered__command' }),
      h(
        'div',
        { class: 'offered__says', id: says },
        h(Now, { one }),
        h('p', {}, saidBy(proposal)),
        runs.map((script) => h('p', { key: script.text }, scriptSaid(script))),
        missingIn(proposal).map((missing) => h('p', { key: missing, class: 'setup__says' }, missing)),
      ),
    ),
  );
};

/** A check that the person adds. @param {{ filling: Filling, row: TypedRow, at: number, remove: () => void }} props */
const OwnCheck = ({ filling, row: { key, name, text }, at, remove }) => {
  const place = `checks.${key}`;
  return h(
    'li',
    { class: 'setup__row setup__row--pair' },
    h(
      'div',
      { class: 'setup__words' },
      h(TextBox, {
        key: 'name',
        filling,
        place: `${place}.name`,
        named: { 'aria-label': tr('Name of your check {at}', { at: at + 1 }) },
        placeholder: tr('Name'),
        value: name ?? '',
        isLong: false,
        isMono: false,
        type: (value) => filling.type((typed) => withCheckWords(typed, key, { name: value })),
      }),
      h(TextBox, {
        key: 'text',
        filling,
        place: `${place}.text`,
        named: { 'aria-label': tr('Command of your check {at}', { at: at + 1 }) },
        placeholder: tr('Command'),
        value: text,
        isLong: BOUNDS.checks.isNamed,
        isMono: true,
        type: (value) => filling.type((typed) => withCheckWords(typed, key, { text: value })),
      }),
    ),
    h('div', { class: 'setup__moves' }, h(RowButton, {
      filling, place: `${place}.remove`, icon: 'cross', words: tr('Remove your check {at}', { at: at + 1 }), act: remove,
    })),
  );
};

/** The checks that the person adds, and what adds one. @param {{ filling: Filling }} props */
function OwnChecks({ filling }) {
  const { form: { typed }, type } = filling;
  const goTo = useNextFocus(filling);
  const onAdd = () => {
    const next = withCheck(typed);
    goTo([`checks.${next.checks.at(-1)?.key ?? ''}.name`]);
    type(() => next);
  };
  return [
    typed.checks.length === 0 ? null : h('ol', { class: 'setup__rows', key: 'rows' }, typed.checks.map((row, at) => h(OwnCheck, {
      key: row.key,
      filling,
      row,
      at,
      remove: () => {
        goTo(afterRow('checks', typed.checks, row.key, 'name'));
        type((now) => withoutCheck(now, row.key));
      },
    }))),
    h(AddRow, { key: 'add', filling, list: 'checks', words: tr('Add a check of your own'), full: null, add: onAdd }),
  ];
}

/** What is said of the checks where the project proposes none. */
const NO_CHECKS = tr('Nothing in the project says how the work is judged. Add a check of your own.');

/** The proposals of one part. @param {{ filling: Filling, part: Part, all: readonly Asked[] }} props */
const PartFound = ({ filling, part, all }) => {
  const { id, 'aria-describedby': notes } = told(filling, part, true);
  const hasNone = part === 'checks' && !filling.form.standing.proposals.some((one) => one.part === part);
  return h(
    'fieldset',
    { class: 'setup__part', id, tabIndex: -1, 'aria-describedby': notes },
    h('legend', {}, WORDS[part].title),
    h('p', { class: 'hint', id: `${id}-hint` }, WORDS[part].says),
    hasNone ? h('p', { class: 'setup__closed' }, NO_CHECKS) : null,
    all.length === 0 ? null : h('ul', { class: 'offered' }, all.map((one) => h(Proposed, { key: one.proposal.id, filling, one }))),
    part === 'checks' ? h(OwnChecks, { filling }) : null,
    h(Notes, { filling, place: part }),
  );
};

/** Lines that are told and not changed here. @param {{ lines: readonly Children[] }} props */
const Lines = ({ lines }) => h('ul', { class: 'offered__lines' }, lines.map((line, at) => h('li', { key: at }, line)));

/** A row of the settings. @param {{ part: Part, name: string, command: string }} props */
const RowSaid = ({ part, name, command }) => [h('span', { class: 'dim', key: 'part' }, WORDS[part].title), ' · ', h('b', { key: 'name' }, withSignsShown(name)), ' ', h(Code, { key: 'command', text: command })];

/** What the person decided and did not come true. @param {{ says: string, rows: readonly import('./machine-project-form.js').Row[] }} props */
const Unmet = ({ says, rows }) => (rows.length === 0
  ? null
  : h('div', { class: 'setup__says' }, h('p', {}, says), h(Lines, { lines: rows.map((row) => h(RowSaid, row)) })));

/** What new settings say of the branch that work begins from. @param {{ base: import('./machine-project.js').NewBase }} props */
const BaseSaid = ({ base }) => {
  const { says, write } = baseSaid(base);
  return write === null
    ? h('p', { class: 'hint' }, says)
    : h('div', { class: 'setup__says' }, h('p', {}, says), h('p', {}, h(Code, { text: write })));
};

/** What is said once something was saved. @param {{ before: Parameters<typeof savedSaid>[0] }} props */
export const ProjectSaved = ({ before }) => {
  const { says, write } = savedSaid(before);
  return write === null ? says : [`${says} `, h(Code, { text: write })];
};

/** What becomes of the file. @param {{ form: import('./machine-project-form.js').ProjectForm }} props */
const Becomes = ({ form }) => {
  const { hasSettings, base, withoutRoom } = form.standing;
  const { taken, left } = unmetOf(form);
  const lines = linesOf(form).filter(({ name, command }) => name !== '' || command !== '');
  const none = hasSettings ? tr('Nothing.') : tr('Nothing yet. A run needs one check at least.');
  return h(
    Group,
    { title: tr('What changes in .git/yw/run.toml') },
    h(Unmet, { says: tr('You chose these, and the project does not propose them any more, or the file says something else now:'), rows: taken }),
    h(Unmet, { says: tr('You left these out, and the settings run them now. “Commands…” changes or removes them:'), rows: left }),
    lines.length === 0 ? h('p', { class: 'setup__closed' }, none) : h(Lines, {
      lines: lines.map((line) => [
        h(RowSaid, { key: 'row', ...line }),
        line.was === null ? null : h('p', { key: 'was', class: 'dim' }, tr('In place of:'), ' ', h(Code, { text: line.was })),
      ]),
    }),
    hasSettings || base === null ? null : h(BaseSaid, { base }),
    withoutRoom === 0 ? null : h('p', { class: 'hint' }, trCount('1 more command would be ticked, but its list has no more room.', '{count} more commands would be ticked, but their list has no more room.', withoutRoom)),
  );
};

/** What the person need not decide, folded. @param {{ filling: Filling, all: readonly Asked[] }} props `all` are the proposals they left out before */
const Folded = ({ filling, all }) => {
  const { form: { standing } } = filling;
  const there = standing.proposals.filter((one) => !isAsked(one));
  const left = leftSaid(standing.left);
  const folds = [
    there.length === 0 ? null : h(Fold, { key: 'there', filling, place: 'there', holds: [], standing, title: tr('In the settings already'), line: h('span', {}, trCount('1 command', '{count} commands', there.length)) }, h(Lines, {
      lines: there.map(({ part, row, now, commands }) => h(RowSaid, { part, name: row, command: now ?? commands[0]?.text ?? '' })),
    })),
    all.length === 0 ? null : h(Fold, { key: 'left-out', filling, place: 'left-out', holds: all.map(({ place }) => place), standing, title: tr('Left out before'), line: h('span', {}, trCount('1 command', '{count} commands', all.length)) }, h('ul', { class: 'offered' }, all.map((one) => h(Proposed, {
      key: one.proposal.id, filling, one, inPart: false,
    })))),
    left.length === 0 ? null : h(Fold, { key: 'aside', filling, place: 'aside', holds: [], standing, title: tr('Not looked at, or not known'), line: h('span', {}, trCount('1 line', '{count} lines', left.length)) }, h(Lines, { lines: left })),
  ].filter((fold) => fold !== null);
  return folds.length === 0 ? null : h('div', { class: 'setup__profiles' }, folds);
};

/** The parts of the settings that are filled from a project, in the order of what a person decides. @type {readonly Part[]} */
const SHOWN = Object.freeze(/** @type {const} */ (['checks', 'prepare', 'before_push', 'clean_up']));

/** The whole form. @param {{ filling: Filling }} props */
export const Project = ({ filling }) => {
  const { standing: { components, questions, notNamed } } = filling.form;
  const all = asked(filling.form);
  const leftOut = all.filter(isLeftOut);
  const shown = all.filter((one) => !isLeftOut(one));
  return [
    h(Group, { key: 'parts', title: tr('What the project consists of') }, components.length === 0
      ? h('p', { class: 'setup__closed' }, tr('Nothing in it is of a kind that yw knows.'))
      : h(Lines, { lines: components.map((one) => [h('b', { key: 'folder' }, folderSaid(one.root)), ' ', h('span', { class: 'dim', key: 'says' }, componentSaid(one))]) })),
    questions.length === 0 ? null : h(Group, { key: 'questions', title: tr('What the project does not decide') }, h(Lines, { lines: questions.map(questionSaid) })),
    SHOWN.map((part) => ({ part, its: shown.filter(({ proposal }) => proposal.part === part) }))
      .filter(({ part, its }) => part === 'checks' || its.length > 0)
      .map(({ part, its }) => h(PartFound, { key: part, filling, part, all: its })),
    notNamed.length === 0 ? null : h(
      Group,
      { key: 'not-named', title: tr('In the settings, though the project does not name it any more') },
      h('p', { class: 'hint' }, tr('It stays as it is. “Commands…” changes or removes it.')),
      h(Lines, { lines: notNamed.map(({ part, row, command }) => h(RowSaid, { part, name: row, command })) }),
    ),
    h(Folded, { key: 'folded', filling, all: leftOut }),
    h(Becomes, { key: 'becomes', form: filling.form }),
  ];
};
