// @ts-check
/**
 * What an admin is asked before something is done to somebody in the project: another role, a new token,
 * their removal; and the form an integration is added with.
 */

import { filledWith } from './kanban-filled.js';
import { FormDialog } from './kanban-form-dialog.js';
import { Field, Stops } from './kanban-form-parts.js';
import { Lock, Refusal, entriesOf } from './kanban-form-sending.js';
import { h, useLayoutEffect, useState } from './preact.js';
import { calledText, heldLines } from './project-words.js';
import { SaidLines } from './said-lines.js';
import { useMaking } from './use-making.js';

/** @typedef {import('./preact.js').ComponentChildren} Children */
/** @typedef {import('./project-desk.js').ProjectDesk} ProjectDesk */
/** @typedef {import('./project-gateway.js').Person} Person */
/** @typedef {import('./project-gateway.js').Integration} Integration */

/** What is said when the page itself went wrong. @param {unknown} error */
const broken = (error) => console.error('yw: the people of the project could not be changed', error);

/**
 * A question before something is done to somebody. While it is on its way the dialog stays: what it
 * answers may be shown only once.
 * @param {{
 *   title: string,
 *   send: string,
 *   ends?: boolean,
 *   stops?: string | null,
 *   making: { busy: boolean, why: string },
 *   submit: (event: SubmitEvent) => void,
 *   close: () => void,
 *   children: Children,
 * }} props
 */
function AskFirst({ title, send, ends = false, stops = null, making: { busy, why }, submit, close, children }) {
  const leave = busy ? () => {} : close;
  return h(FormDialog, {
    title,
    send,
    ends,
    busy,
    stops,
    stays: busy,
    close: leave,
    putAway: { words: 'Cancel', run: leave },
    submit,
    children: [children, h(Refusal, { key: 'why', why })],
  });
}

/** What a person is told before a role is changed: of somebody else, or of their own. */
const ROLE_WORDS = Object.freeze({
  admin: 'An admin adds and removes people, makes new tokens, changes roles and how the project looks, and can have the project deleted.',
  member: 'They go on with their work, and lose what only an admin can do. The invitations they made that nobody used yet are withdrawn.',
  own: 'You go on with your work, and lose what only an admin can do. The invitations you made that nobody used yet are withdrawn. Only another admin can take this back.',
});

/** @param {{ desk: ProjectDesk, one: Person, isOwn: boolean, close: () => void }} props */
export function ChangeRole({ desk, one, isOwn, close }) {
  const making = useMaking(close);
  const role = one.role === 'admin' ? 'member' : 'admin';
  const words = role === 'admin' ? 'Make an admin' : 'Make a member';
  return h(AskFirst, {
    title: isOwn ? 'Stop being an admin?' : `${words}: ${calledText(one)}`,
    send: words,
    making,
    submit: () => { making.make(() => desk.changeRole(one, role)).catch(broken); },
    close,
    children: h('p', {}, isOwn ? ROLE_WORDS.own : ROLE_WORDS[role]),
  });
}

/** What a new token undoes, for a person and for a program. */
const TOKEN_UNDOES = Object.freeze({
  person: [
    'Every token they have stops working at once, on every machine.',
    'Their browser sessions end.',
    'Their notification channels are unlinked, and they confirm each one again.',
    'What they asked of their machines and has not begun is forgotten.',
    'The invitations they made that nobody used yet are withdrawn.',
  ],
  integration: ['Every token it has stops working at once, so the program needs the new one.'],
});

/**
 * @param {{ desk: ProjectDesk, one: Person | Integration, onIssued: (token: string) => void, close: () => void }} props
 */
export function NewToken({ desk, one, onIssued, close }) {
  const making = useMaking(() => {});
  return h(AskFirst, {
    title: `Make a new token for ${calledText(one)}`,
    send: 'Make a new token',
    making,
    submit: () => {
      making.make(async () => {
        const answer = await desk.newToken(one.handle);
        if (answer.kind === 'refused') {
          return answer.why;
        }
        onIssued(answer.value);
        return '';
      }).catch(broken);
    },
    close,
    children: h(SaidLines, { lines: 'role' in one ? TOKEN_UNDOES.person : TOKEN_UNDOES.integration }),
  });
}

/**
 * What somebody holds, as far as it is known: it is read when the dialog opens, and again when the person
 * asks for it.
 * @param {ProjectDesk} desk
 * @param {string} handle
 */
function useHoldings(desk, handle) {
  const [held, setHeld] = useState(/** @type {'reading' | 'failed' | import('./project-gateway.js').Holdings} */ ('reading'));
  const read = () => {
    setHeld('reading');
    desk.holdings(handle).then((holdings) => setHeld(holdings ?? 'failed'), broken);
  };
  useLayoutEffect(read, []);
  return { held, read };
}

/** Why somebody cannot be removed yet, while it is not told what they hold. */
const UNTOLD = Object.freeze({ reading: 'Reading what they hold…', failed: 'What they hold could not be read.' });

/**
 * @param {{
 *   desk: ProjectDesk,
 *   one: Person | Integration,
 *   onRemoved: (removed: import('./project-gateway.js').Removed) => void,
 *   close: () => void,
 * }} props
 */
export function Remove({ desk, one, onRemoved, close }) {
  const making = useMaking(() => {});
  const { held, read } = useHoldings(desk, one.handle);
  const [typed, setTyped] = useState('');
  const untold = typeof held === 'string' ? UNTOLD[held] : null;
  const stops = untold ?? (typed.trim() === one.handle ? null : `Type ${one.handle} to remove them.`);
  return h(AskFirst, {
    title: `Remove ${calledText(one)}`,
    send: 'Remove',
    ends: true,
    stops,
    making,
    submit: () => {
      making.make(async () => {
        const answer = await desk.remove(one.handle);
        if (answer.kind === 'refused') {
          return answer.why;
        }
        onRemoved(answer.value);
        return '';
      }).catch(broken);
    },
    close,
    children: [
      h('div', { key: 'held', class: 'held', 'aria-live': 'polite' }, typeof held === 'string' ? null : h(SaidLines, { lines: heldLines(held) })),
      held === 'failed' ? h('p', { key: 'again' }, h('button', { type: 'button', class: 'btn btn--small', onClick: read }, 'Ask again')) : null,
      h('p', { key: 'gone' }, 'What their runs did, step by step, is deleted for good. Their tokens stop working and their browser sessions end. Their messages and the history of items stay, and nobody else can take their handle.'),
      h(Lock, {
        key: 'handle',
        busy: making.busy,
        children: h(Field, {
          id: 'remove-handle',
          label: `Type ${one.handle}`,
          children: h('input', {
            class: 'input mono',
            id: 'remove-handle',
            autocomplete: 'off',
            autocapitalize: 'none',
            spellcheck: false,
            value: typed,
            onInput: (/** @type {Event} */ { currentTarget }) => {
              if (currentTarget instanceof HTMLInputElement) {
                setTyped(currentTarget.value);
              }
            },
          }),
        }),
      }),
      h(Stops, { key: 'stops', why: stops }),
    ],
  });
}

/** @param {{ desk: ProjectDesk, onIssued: (handle: string, token: string) => void, close: () => void }} props */
export function AddIntegration({ desk, onIssued, close }) {
  const making = useMaking(() => {});
  return h(AskFirst, {
    title: 'Add an integration',
    send: 'Add it',
    making,
    submit: ({ currentTarget }) => {
      if (!(currentTarget instanceof HTMLFormElement)) {
        return;
      }
      const filled = filledWith(entriesOf(currentTarget));
      const integration = { name: filled.text('name'), handle: filled.text('handle') };
      making.make(async () => {
        const answer = await desk.addIntegration(integration);
        if (answer.kind === 'refused') {
          return answer.why;
        }
        onIssued(integration.handle, answer.value);
        return '';
      }).catch(broken);
    },
    close,
    children: h(Lock, {
      busy: making.busy,
      children: [
        h('p', { key: 'says' }, 'A program that brings items in from another tracker, under a name and a token of its own. People join by an invitation.'),
        h(Field, {
          key: 'name',
          id: 'integration-name',
          label: 'Name',
          children: h('input', { class: 'input', id: 'integration-name', name: 'name', required: true, autocomplete: 'off' }),
        }),
        h(Field, {
          key: 'handle',
          id: 'integration-handle',
          label: 'Handle',
          hint: 'Small letters, digits and -, 32 at most. It cannot be changed later.',
          children: h('input', {
            class: 'input mono',
            id: 'integration-handle',
            name: 'handle',
            required: true,
            autocomplete: 'off',
            autocapitalize: 'none',
            spellcheck: false,
            'aria-describedby': 'integration-handle-hint',
          }),
        }),
      ],
    }),
  });
}
