// @ts-check
/** The tool servers there are, in the form of what agents are given. */

import { Field } from './kanban-form-parts.js';
import { AddRow, RowButton, afterRow, useNextFocus } from './machine-rows-view.js';
import { Notes, PickSpot, TextBox, idAt } from './machine-setup-fields.js';
import { MOST } from './machine-tools-bounds.js';
import { Cell, NO_TEXTS, Pair, called, whole } from './machine-tools-fields.js';
import { withHeader, withHeaderWords, withServer, withServerWords, withoutHeader, withoutServer } from './machine-tools-form.js';
import { FULL, LONGER_THAN_FORM } from './machine-tools-words.js';
import { h } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./preact.js').ComponentChildren} Children */
/** @typedef {import('./machine-tools-fields.js').Filling} Filling */
/** @typedef {import('./machine-tools-form.js').Kind} Kind */
/** @typedef {import('./machine-tools-form.js').TypedServer} TypedServer */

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
    { class: 'setup__part', role: 'group', 'aria-label': tr('Headers'), ...spot },
    h('p', { class: 'setup__does' }, tr('Headers')),
    h('p', { class: 'hint', id: `${spot.id}-hint` }, tr('Each is sent with the whole value of a variable, so a word such as Bearer stands in that value too. The variable is one that the agent has, or one under “Variables passed on” in “Commands…”.')),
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
            words: tr('Remove {called}', { called: called(name, tr('header {at}', { at: at + 1 })) }),
            act: () => {
              goTo(afterRow(list, headers, header, 'name'));
              filling.type((typed) => withoutHeader(typed, key, header));
            },
          },
        },
        h(Cell, { filling, place: `${place}.name`, label: tr('Name of header {at}', { at: at + 1 }), value: name, placeholder: 'Authorization', isLong: false, type: (value) => type({ name: value }) }),
        h(Cell, { filling, place: `${place}.variable`, label: tr('Variable of header {at}', { at: at + 1 }), value: variable, placeholder: 'TRACKER_AUTH', isLong: false, type: (value) => type({ variable: value }) }),
      );
    })),
    h(Notes, { filling, place: list }),
    h(AddRow, { filling, list, words: tr('Add a header'), full: headers.length >= MOST.headers ? FULL.headers : null, add }),
  );
}

/** The kinds of a tool server, and what each is called. @type {readonly { value: Kind, label: string }[]} */
const KINDS = Object.freeze([{ value: 'program', label: tr('A program') }, { value: 'address', label: tr('An address') }]);

/** What is said of the arguments: a program is started in the tree of its run, and only a path that is all of an argument is made whole. */
const ARGUMENTS = tr('One on each line. A path to a file, such as tools/server.sh, leads to the main checkout. Inside an option, such as config=tools/x.json, it does not: write the whole path there.');

/** What says how a server of a kind is reached. @type {Readonly<Record<Kind, (props: { filling: Filling, server: TypedServer, type: (words: { command?: string, arguments?: string, url?: string }) => void }) => Children>>} */
const REACHED = Object.freeze({
  program: ({ filling, server, type }) => [
    h(Labelled, {
      key: 'command', filling, place: `servers.${server.key}.command`, label: tr('Program'), value: server.command, placeholder: './bin/tracker-tools', isMono: true, type: (command) => type({ command }),
    }),
    h(Labelled, {
      key: 'arguments', filling, place: `servers.${server.key}.arguments`, label: tr('Arguments'), hint: ARGUMENTS, value: server.arguments, isMono: true, type: (text) => type({ arguments: text }),
    }),
  ],
  address: ({ filling, server, type }) => [
    h(Labelled, {
      key: 'url', filling, place: `servers.${server.key}.url`, label: tr('Address'), value: server.url, placeholder: 'https://tools.example.com/mcp', isMono: true, type: (url) => type({ url }),
    }),
    h(Headers, { key: 'headers', filling, server }),
  ],
});

/** One tool server. @param {{ filling: Filling, server: TypedServer, at: number, remove: () => void }} props */
const Server = ({ filling, server, at, remove }) => {
  const { key, name, kind } = server;
  const place = `servers.${key}`;
  const type = (/** @type {Parameters<typeof withServerWords>[2]} */ words) => filling.type((typed) => withServerWords(typed, key, words));
  const says = called(name, tr('Tool server {at}', { at: at + 1 }));
  return h(
    'li',
    {},
    h(
      'div',
      { class: 'setup__server', role: 'group', 'aria-label': says },
      h(
        'div',
        { class: 'setup__named' },
        h(Labelled, { filling, place: `${place}.name`, label: tr('Name'), value: name, placeholder: 'tracker', isLong: false, isMono: true, type: (value) => type({ name: value }) }),
        h(PickSpot, {
          filling,
          place: `${place}.kind`,
          label: tr('What it is'),
          value: kind,
          options: KINDS,
          pick: (value) => {
            const picked = KINDS.find((one) => one.value === value);
            if (picked !== undefined) {
              type({ kind: picked.value });
            }
          },
        }),
        h(RowButton, { filling, place: `${place}.remove`, icon: 'cross', words: tr('Remove {called}', { called: says }), act: remove }),
      ),
      REACHED[kind]({ filling, server, type }),
    ),
  );
};

/** The tool servers there are. @param {{ filling: Filling }} props */
export function Servers({ filling }) {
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
    h('legend', {}, tr('Tool servers')),
    h(
      'p',
      { class: 'hint', id: `${spot.id}-hint` },
      tr('A program is started on that machine as you, outside the limits of the agent: it can do what you can, git push and your files included. The name, the program, its arguments and the address are kept openly with each run, so write no passwords there.'),
    ),
    standing.servers === null ? h('p', { class: 'setup__closed' }, `${LONGER_THAN_FORM.servers} ${tr('From here an agent can only lose one that it has.')}`) : null,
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
    servers === null ? null : h(AddRow, { filling, list: 'servers', words: tr('Add a tool server'), full: servers.length >= MOST.servers ? FULL.servers : null, add }),
  );
}
