// @ts-check
/** The parts of the form of what agents are given: the tool servers there are, and what each agent gets. */

import { Field } from './kanban-form-parts.js';
import { Fold } from './machine-fold.js';
import { DOES } from './machine-roles.js';
import { AddRow, RowButton, afterRow, useNextFocus } from './machine-rows-view.js';
import { Notes, PickSpot, TextBox, idAt, told } from './machine-setup-fields.js';
import { MOST } from './machine-tools-bounds.js';
import {
  inFile, ticksOf, withGiven, withHeader, withHeaderWords, withServer, withServerWords, withVariable, withVariableWords, withoutHeader,
  withoutServer, withoutVariable,
} from './machine-tools-form.js';
import { FULL, lineSaid, longerThanForm } from './machine-tools-words.js';
import { h } from './preact.js';

/** @typedef {import('./preact.js').ComponentChildren} Children */
/** @typedef {import('./machine-tools-form.js').Kind} Kind */
/** @typedef {import('./machine-tools-form.js').TypedAgent} TypedAgent */
/** @typedef {import('./machine-tools-form.js').TypedServer} TypedServer */
/** @typedef {import('./machine-tools-form.js').TypedTools} TypedTools */

/**
 * The form, as it is filled.
 * @typedef {import('./machine-setup-fields.js').Beside & {
 *   form: import('./machine-tools-form.js').ToolsForm,
 *   type: (change: (typed: TypedTools) => TypedTools) => void,
 * }} Filling
 */

/** What tells a list, or what stands in it, from the others where the focus can go to it as a whole. @param {Filling} filling @param {string} place @param {boolean} [hinted] */
const whole = (filling, place, hinted) => {
  const { id, 'aria-describedby': notes } = told(filling, place, hinted);
  return { id, tabIndex: -1, 'aria-describedby': notes };
};

/** What a person calls something, or what stands for that while it has no name. @param {string} name @param {string} other */
const called = (name, other) => (name.trim() === '' ? other : name);

/**
 * A row of two texts and the button that removes it.
 * @param {{ remove: { filling: Filling, place: string, words: string, act: () => void }, children?: Children }} props
 */
const Pair = ({ remove, children }) => h(
  'li',
  { class: 'setup__row setup__row--pair' },
  h('div', { class: 'setup__pair' }, children),
  h('div', { class: 'setup__moves' }, h(RowButton, { ...remove, icon: 'cross' })),
);

/** What keeps the list of the person's saved texts away: an @ in an address or a password asks for none. */
const NO_TEXTS = Object.freeze({ 'data-no-texts': '' });

/** One text of a row, named for whoever does not see its list. @param {Omit<Parameters<typeof TextBox>[0], 'named' | 'isMono'> & { label: string }} props */
const Cell = ({ label, ...box }) => h('div', { class: 'setup__words' }, h(TextBox, { ...box, named: { ...NO_TEXTS, 'aria-label': label }, isMono: true }));

/** A text of a server, under its label. @param {Omit<Parameters<typeof TextBox>[0], 'isLong'> & { label: string, hint?: string, isLong?: boolean }} props */
const Labelled = ({ label, hint, isLong = true, ...box }) => h(Field, {
  id: idAt(box.filling, box.place),
  label,
  hint,
  children: h('div', { class: 'setup__words' }, h(TextBox, { ...box, named: NO_TEXTS, isLong, hinted: hint !== undefined })),
});

/** What is sent to an address. @param {{ filling: Filling, server: TypedServer }} props */
function Headers({ filling, server: { key, headers } }) {
  const goTo = useNextFocus(filling);
  const list = `servers.${key}.headers`;
  const spot = whole(filling, list, true);
  const add = () => {
    const next = withHeader(filling.form.typed, key);
    goTo([`${list}.${next.servers?.find((one) => one.key === key)?.headers.at(-1)?.key ?? ''}.name`]);
    filling.type(() => next);
  };
  return h(
    'div',
    { class: 'setup__part', role: 'group', 'aria-label': 'Headers', ...spot },
    h('p', { class: 'setup__does' }, 'Headers'),
    h('p', { class: 'hint', id: `${spot.id}-hint` }, 'Each is sent with the whole value of a variable, so a word such as Bearer stands in that value too. The variable is one that the agent has, or one under “Variables passed on” in “Commands…”.'),
    headers.length === 0 ? null : h('ul', { class: 'setup__rows' }, headers.map(({ key: header, name, variable }, at) => {
      const place = `${list}.${header}`;
      const type = (/** @type {Partial<import('./machine-tools.js').Header>} */ words) => filling.type((typed) => withHeaderWords(typed, key, header, words));
      return h(
        Pair,
        {
          key: header,
          remove: {
            filling,
            place: `${place}.remove`,
            words: `Remove ${called(name, `header ${at + 1}`)}`,
            act: () => {
              goTo(afterRow(list, headers, header, 'name'));
              filling.type((typed) => withoutHeader(typed, key, header));
            },
          },
        },
        h(Cell, { filling, place: `${place}.name`, label: `Name of header ${at + 1}`, value: name, placeholder: 'Authorization', isLong: false, type: (value) => type({ name: value }) }),
        h(Cell, { filling, place: `${place}.variable`, label: `Variable of header ${at + 1}`, value: variable, placeholder: 'TRACKER_AUTH', isLong: false, type: (value) => type({ variable: value }) }),
      );
    })),
    h(Notes, { filling, place: list }),
    h(AddRow, { filling, list, words: 'Add a header', full: headers.length >= MOST.headers ? FULL.headers : null, add }),
  );
}

/** The kinds of a tool server, and what each is called. @type {readonly { value: Kind, label: string }[]} */
const KINDS = Object.freeze([{ value: 'program', label: 'A program' }, { value: 'address', label: 'An address' }]);

/** What says how a server of a kind is reached. @type {Readonly<Record<Kind, (props: { filling: Filling, server: TypedServer, type: (words: { command?: string, arguments?: string, url?: string }) => void }) => Children>>} */
const REACHED = Object.freeze({
  program: ({ filling, server, type }) => [
    h(Labelled, {
      key: 'command', filling, place: `servers.${server.key}.command`, label: 'Program', value: server.command, placeholder: './bin/tracker-tools', isMono: true, type: (command) => type({ command }),
    }),
    h(Labelled, {
      key: 'arguments', filling, place: `servers.${server.key}.arguments`, label: 'Arguments', hint: 'One on each line.', value: server.arguments, isMono: true, type: (text) => type({ arguments: text }),
    }),
  ],
  address: ({ filling, server, type }) => [
    h(Labelled, {
      key: 'url', filling, place: `servers.${server.key}.url`, label: 'Address', value: server.url, placeholder: 'https://tools.example.com/mcp', isMono: true, type: (url) => type({ url }),
    }),
    h(Headers, { key: 'headers', filling, server }),
  ],
});

/** One tool server. @param {{ filling: Filling, server: TypedServer, at: number, remove: () => void }} props */
const Server = ({ filling, server, at, remove }) => {
  const { key, name, kind } = server;
  const place = `servers.${key}`;
  const type = (/** @type {Parameters<typeof withServerWords>[2]} */ words) => filling.type((typed) => withServerWords(typed, key, words));
  const says = called(name, `Tool server ${at + 1}`);
  return h(
    'li',
    {},
    h(
      'div',
      { class: 'setup__server', role: 'group', 'aria-label': says },
      h(
        'div',
        { class: 'setup__named' },
        h(Labelled, { filling, place: `${place}.name`, label: 'Name', value: name, placeholder: 'tracker', isLong: false, isMono: true, type: (value) => type({ name: value }) }),
        h(PickSpot, {
          filling,
          place: `${place}.kind`,
          label: 'What it is',
          value: kind,
          options: KINDS,
          pick: (value) => {
            const picked = KINDS.find((one) => one.value === value);
            if (picked !== undefined) {
              type({ kind: picked.value });
            }
          },
        }),
        h(RowButton, { filling, place: `${place}.remove`, icon: 'cross', words: `Remove ${says}`, act: remove }),
      ),
      REACHED[kind]({ filling, server, type }),
    ),
  );
};

/** The tool servers there are. @param {{ filling: Filling }} props */
function Servers({ filling }) {
  const goTo = useNextFocus(filling);
  const { typed, standing } = filling.form;
  const { servers } = typed;
  const spot = whole(filling, 'servers', true);
  const add = () => {
    const next = withServer(typed);
    goTo([`servers.${next.servers?.at(-1)?.key ?? ''}.name`]);
    filling.type(() => next);
  };
  return h(
    'fieldset',
    { class: 'setup__part', ...spot },
    h('legend', {}, 'Tool servers'),
    h(
      'p',
      { class: 'hint', id: `${spot.id}-hint` },
      'A program is started on that machine as you, outside the limits of the agent: it can do what you can, git push and your files included. The name, the program, its arguments and the address are kept openly with each run, so write no passwords there.',
    ),
    standing.servers === null ? h('p', { class: 'setup__closed' }, `${longerThanForm('tool servers')} From here an agent can only lose one that it has.`) : null,
    servers === null || servers.length === 0 ? null : h('ul', { class: 'setup__servers' }, servers.map((server, at) => h(Server, {
      key: server.key,
      filling,
      server,
      at,
      remove: () => {
        goTo(afterRow('servers', servers, server.key, 'name'));
        filling.type((now) => withoutServer(now, server.key));
      },
    }))),
    h(Notes, { filling, place: 'servers' }),
    servers === null ? null : h(AddRow, { filling, list: 'servers', words: 'Add a tool server', full: servers.length >= MOST.servers ? FULL.servers : null, add }),
  );
}

/** What is said of a program that takes none of something. @param {string} program @param {string} what @param {boolean} hasSome whether the file gives it some all the same */
const takesNone = (program, what, hasSome) => `${program} takes no ${what}.${hasSome ? ' What it is given here can only be removed.' : ''}`;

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
      { class: 'setup__part', role: 'group', 'aria-label': 'Variables', ...whole(filling, list) },
      its !== null && its.variables === null ? h('p', { class: 'setup__closed' }, longerThanForm('variables')) : null,
      noVariables === null ? null : h('p', { class: 'hint' }, takesNone(noVariables, 'variables', rows.length > 0)),
      rows.length === 0 ? null : h('ul', { class: 'setup__rows' }, rows.map(({ key: row, name, value }, at) => h(
        Pair,
        {
          key: row,
          remove: {
            filling,
            place: `${list}.${row}.remove`,
            words: `Remove ${called(name, `variable ${at + 1}`)}`,
            act: () => {
              goTo(afterRow(list, rows, row, 'name'));
              type((now) => withoutVariable(now, key, row));
            },
          },
        },
        h(Cell, {
          filling,
          place: `${list}.${row}.name`,
          label: `Name of variable ${at + 1}`,
          value: name,
          placeholder: 'LOG_LEVEL',
          isLong: false,
          isFixed: noVariables !== null,
          type: (text) => type((now) => withVariableWords(now, key, row, { name: text })),
        }),
        h(Cell, {
          filling,
          place: `${list}.${row}.value`,
          label: `Value of variable ${at + 1}`,
          value,
          placeholder: 'Its value, which can be empty',
          isLong: true,
          isFixed: noVariables !== null,
          type: (text) => type((now) => withVariableWords(now, key, row, { value: text })),
        }),
      ))),
      h(Notes, { filling, place: list }),
      variables === null || noVariables !== null ? null : h(AddRow, { filling, list, words: 'Add a variable', full: rows.length >= MOST.variables ? FULL.variables : null, add }),
    ),
    given === null ? h('p', { class: 'hint' }, 'An agent that reviews is given no tool servers.') : h(
      'div',
      { class: 'setup__part', role: 'group', 'aria-label': 'Tool servers', ...whole(filling, `${place}.servers`) },
      noServers === null ? null : h('p', { class: 'hint' }, takesNone(noServers, 'tool servers', ticks.length > 0)),
      ticks.length === 0 ? null : h(
        'div',
        { class: 'setup__ticks' },
        h('span', { class: 'hint' }, 'Tool servers:'),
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
const Agents = ({ filling }) => {
  const { agents } = filling.form.typed;
  const profiles = [...new Set(agents.map(({ profile }) => profile))].filter((profile) => profile !== null);
  const spot = whole(filling, 'agents', true);
  return h(
    'fieldset',
    { class: 'setup__part setup__agents', ...spot },
    h('legend', {}, 'What each agent gets'),
    h(
      'p',
      { class: 'hint', id: `${spot.id}-hint` },
      'The agent sees its variables, and so does everything it starts. The preparation, the checks and the other agent of a run do not. Better leave a password in the terminal and name it under “Variables passed on” in “Commands…”.',
    ),
    h(Notes, { filling, place: 'agents' }),
    agents.filter(({ profile }) => profile === null).map((agent) => h(AgentGets, { key: agent.key, filling, agent })),
    profiles.length === 0 ? null : h('div', { class: 'setup__profiles' }, profiles.map((profile) => h(Profile, { key: profile, filling, profile }))),
  );
};

/** The whole form: the tool servers, then who gets what. @param {{ filling: Filling }} props */
export const Tools = ({ filling }) => [h(Servers, { key: 'servers', filling }), h(Agents, { key: 'agents', filling })];
