// @ts-check
/** What each agent gets, in the form of what agents are given: its variables, and which of the tool servers. */

import { Fold } from './machine-fold.js';
import { DOES } from './machine-roles.js';
import { AddRow, afterRow, useNextFocus } from './machine-rows-view.js';
import { Notes, told } from './machine-setup-fields.js';
import { MOST } from './machine-tools-bounds.js';
import { Cell, Pair, called, whole } from './machine-tools-fields.js';
import { inFile, ticksOf, withGiven, withVariable, withVariableWords, withoutVariable } from './machine-tools-form.js';
import { FULL, LONGER_THAN_FORM, lineSaid } from './machine-tools-words.js';
import { h } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./machine-tools-fields.js').Filling} Filling */
/** @typedef {import('./machine-tools-form.js').TypedAgent} TypedAgent */

/** What is said of a program that takes none of something. @param {string} none that it takes none @param {boolean} hasSome whether the file gives it some all the same */
const takesNone = (none, hasSome) => (hasSome ? `${none} ${tr('What it is given here can only be removed.')}` : none);

/** What an agent is given: its variables, and which of the tool servers. @param {{ filling: Filling, agent: TypedAgent }} props */
function AgentGets({ filling, agent }) {
  const goTo = useNextFocus(filling);
  const { form, type } = filling;
  const { key, role, variables, given } = agent;
  const place = `agents.${key}`;
  const list = `${place}.variables`;
  const its = inFile(form.standing, key);
  const [noVariables, noServers] = [its?.takesNoVariables ?? null, its?.takesNoServers ?? null];
  const rows = variables ?? [];
  const ticks = ticksOf(form, key);
  const add = () => {
    const next = withVariable(form.typed, key);
    goTo([`${list}.${next.agents.find((one) => one.key === key)?.variables?.at(-1)?.key ?? ''}.name`]);
    type(() => next);
  };
  return h(
    'div',
    { class: 'setup__role', role: 'group', 'aria-label': DOES[role], ...whole(filling, place) },
    h('p', { class: 'setup__does' }, DOES[role]),
    h(
      'div',
      { class: 'setup__part', role: 'group', 'aria-label': tr('Variables'), ...whole(filling, list) },
      its !== null && its.variables === null ? h('p', { class: 'setup__closed' }, LONGER_THAN_FORM.variables) : null,
      noVariables === null ? null : h('p', { class: 'hint' }, takesNone(tr('{program} takes no variables.', { program: noVariables }), rows.length > 0)),
      rows.length === 0 ? null : h('ul', { class: 'setup__rows' }, rows.map(({ key: row, name, value }, at) => h(
        Pair,
        {
          key: row,
          remove: {
            filling,
            place: `${list}.${row}.remove`,
            words: tr('Remove {called}', { called: called(name, tr('variable {at}', { at: at + 1 })) }),
            act: () => {
              goTo(afterRow(list, rows, row, 'name'));
              type((now) => withoutVariable(now, key, row));
            },
          },
        },
        h(Cell, {
          filling,
          place: `${list}.${row}.name`,
          label: tr('Name of variable {at}', { at: at + 1 }),
          value: name,
          placeholder: 'LOG_LEVEL',
          isLong: false,
          isFixed: noVariables !== null,
          type: (text) => type((now) => withVariableWords(now, key, row, { name: text })),
        }),
        h(Cell, {
          filling,
          place: `${list}.${row}.value`,
          label: tr('Value of variable {at}', { at: at + 1 }),
          value,
          placeholder: tr('Its value, which can be empty'),
          isLong: true,
          isFixed: noVariables !== null,
          type: (text) => type((now) => withVariableWords(now, key, row, { value: text })),
        }),
      ))),
      h(Notes, { filling, place: list }),
      variables === null || noVariables !== null ? null : h(AddRow, { filling, list, words: tr('Add a variable'), full: rows.length >= MOST.variables ? FULL.variables : null, add }),
    ),
    given === null ? h('p', { class: 'hint' }, tr('An agent that reviews is given no tool servers.')) : h(
      'div',
      { class: 'setup__part', role: 'group', 'aria-label': tr('Tool servers'), ...whole(filling, `${place}.servers`) },
      noServers === null ? null : h('p', { class: 'hint' }, takesNone(tr('{program} takes no tool servers.', { program: noServers }), ticks.length > 0)),
      ticks.length === 0 ? null : h(
        'div',
        { class: 'setup__ticks' },
        h('span', { class: 'hint' }, tr('Tool servers:')),
        ticks.map(({ id, name, isGiven }) => h('label', { key: id, class: 'check' }, h('input', {
          ...told(filling, `${place}.servers.${id}`),
          type: 'checkbox',
          checked: isGiven,
          onInput: (/** @type {Event} */ { currentTarget }) => {
            if (currentTarget instanceof HTMLInputElement) {
              const { checked } = currentTarget;
              type((now) => withGiven(now, key, id, checked));
            }
          },
        }), h('span', {}, name))),
      ),
      ticks.map(({ id }) => h(Notes, { key: id, filling, place: `${place}.servers.${id}` })),
      h(Notes, { filling, place: `${place}.servers` }),
    ),
    h(Notes, { filling, place }),
  );
}

/** What an agent gets, told while its profile is folded. @param {Filling} filling @param {TypedAgent} agent */
const lineOf = ({ form }, { key, role, variables }) => `${DOES[role]}: ${lineSaid(variables?.length ?? null, ticksOf(form, key).filter(({ isGiven }) => isGiven).map(({ name }) => name))}`;

/** What the agents of a profile get. @param {{ filling: Filling, profile: string }} props */
const Profile = ({ filling, profile }) => {
  const agents = filling.form.typed.agents.filter((agent) => agent.profile === profile);
  return h(
    Fold,
    {
      filling,
      place: `agents.${profile}`,
      holds: agents.map(({ key }) => `agents.${key}`),
      standing: filling.form.standing,
      title: profile,
      line: agents.map((agent) => h('span', { key: agent.key }, lineOf(filling, agent))),
    },
    agents.map((agent) => h(AgentGets, { key: agent.key, filling, agent })),
  );
};

/** What each agent gets: the usual ones, and those that a profile names, in the order the machine tells them. @param {{ filling: Filling }} props */
export const Agents = ({ filling }) => {
  const { agents } = filling.form.typed;
  const profiles = [...new Set(agents.map(({ profile }) => profile))].filter((profile) => profile !== null);
  const spot = whole(filling, 'agents', true);
  return h(
    'fieldset',
    { class: 'setup__part setup__agents', ...spot },
    h('legend', {}, tr('What each agent gets')),
    h(
      'p',
      { class: 'hint', id: `${spot.id}-hint` },
      tr('The agent sees its variables, and so does everything it starts. The preparation, the checks and the other agent of a run do not. Better leave a password in the terminal and name it under “Variables passed on” in “Commands…”.'),
    ),
    h(Notes, { filling, place: 'agents' }),
    agents.filter(({ profile }) => profile === null).map((agent) => h(AgentGets, { key: agent.key, filling, agent })),
    profiles.length === 0 ? null : h('div', { class: 'setup__profiles' }, profiles.map((profile) => h(Profile, { key: profile, filling, profile }))),
  );
};
