// @ts-check
/**
 * What the page that joins a project shows: what the link leads into and the form to join with, and then
 * the token of the new member, once.
 */

import { clockText } from './clock-text.js';
import { GivesUp, Title } from './entry-card.js';
import { filledWith } from './kanban-filled.js';
import { Lock, Refusal, entriesOf } from './kanban-form-sending.js';
import { h, useLayoutEffect, useRef } from './preact.js';
import { Shown } from './project-look.js';
import { calledText } from './project-words.js';
import { Secret } from './secret-text.js';
import { tr, trOf, trWith } from './translate.js';

/** @typedef {import('./join-desk.js').JoinDesk} JoinDesk */
/** @typedef {import('./join-desk.js').JoinState} JoinState */
/** @typedef {import('./join-desk.js').Invitation} Invitation */
/** @typedef {import('./join-desk.js').FieldName} FieldName */
/** @typedef {import('./entry-card.js').KeepsWords} KeepsWords */

/** The id of the control of a field. @param {FieldName} name */
const idOf = (name) => `join-${name}`;

const SEND_ID = 'join-send';

/** What is said when the page itself went wrong. @param {unknown} error */
const broken = (error) => console.error('yw: joining the project failed', error);

/** What the fields of the form ask for. @type {readonly { name: FieldName, label: string, hint: string, attributes: Readonly<Record<string, unknown>> }[]} */
const FIELDS = [
  {
    name: 'handle',
    label: tr('Handle'),
    hint: tr('The others write to you by it, and it cannot be changed later. Small letters, digits and -, 32 at most.'),
    attributes: { class: 'input mono', required: true, autocomplete: 'off', autocapitalize: 'none', spellcheck: false },
  },
  { name: 'name', label: trOf('a person', 'Name'), hint: tr('How the others see you.'), attributes: { class: 'input', required: true, autocomplete: 'name' } },
];

/** @param {{ field: typeof FIELDS[number], why: string | null }} props `why` it was refused */
const JoinField = ({ field: { name, label, hint, attributes }, why }) => {
  const id = idOf(name);
  return h(
    'div',
    { class: 'field' },
    h('label', { for: id }, label),
    h('input', { ...attributes, id, name, 'aria-invalid': why === null ? undefined : 'true', 'aria-describedby': `${id}-hint` }),
    h('p', { class: why === null ? 'hint' : 'field-error', id: `${id}-hint` }, why ?? hint),
  );
};

/** What the person is invited as. @type {Readonly<Record<Invitation['role'], (name: string) => string>>} */
const INVITES = Object.freeze({
  admin: (name) => tr('{name} invites you as an admin, who manages the project.', { name }),
  member: (name) => tr('{name} invites you as a member.', { name }),
});

/** Who invites, as what, and until when. @param {{ invitation: Invitation }} props */
const Invited = ({ invitation: { by, role, until } }) => h(
  'p',
  {},
  INVITES[role](calledText(by)),
  ' ',
  tr('The link works once, until {time}.', { time: clockText(until, new Date()) }),
);

/** What is said while the form cannot be sent, by where the page stands. @type {Readonly<Partial<Record<JoinState['at'], string>>>} */
const WAITS = Object.freeze({
  joining: tr('Joining…'),
  checking: tr('No answer came. Checking whether you joined already…'),
  lost: tr('No answer came again, so you may or may not have joined. Check again: nobody joins twice.'),
});

/** @param {{ desk: JoinDesk, state: Extract<JoinState, { invitation: Invitation }>, keepsWords: KeepsWords, isUsed: boolean }} props */
function JoinForm({ desk, state, keepsWords, isUsed }) {
  const { at, invitation } = state;
  const { signedIn } = invitation;
  const refused = state.at === 'form' ? state.refused : null;
  const isLocked = at !== 'form';
  useLayoutEffect(() => {
    if (refused !== null) {
      document.getElementById(refused.field === null ? SEND_ID : idOf(refused.field))?.focus();
    }
  }, [refused]);

  /** @param {SubmitEvent} event */
  const onSubmit = (event) => {
    event.preventDefault();
    if (isLocked || !(event.currentTarget instanceof HTMLFormElement)) {
      return;
    }
    const filled = filledWith(entriesOf(event.currentTarget));
    desk.join({ handle: filled.text('handle'), name: filled.text('name'), agrees: filled.text('agrees') !== '' }).catch(broken);
  };

  return h(
    'form',
    { class: 'login__card', onSubmit },
    h(Title, { isUsed, children: trWith('Join {project}', { project: h(Shown, { project: invitation }) }) }),
    h(Invited, { invitation }),
    h(Lock, {
      busy: isLocked,
      children: [
        FIELDS.map((field) => h(JoinField, { key: field.name, field, why: refused?.field === field.name ? refused.why : null })),
        signedIn === null ? null : h(GivesUp, { key: `agrees-${signedIn.member}`, signedIn, losesWords: keepsWords(signedIn.member) }),
      ],
    }),
    h('p', { class: 'form-stops', role: 'status' }, WAITS[at] ?? null),
    h(Refusal, { why: refused?.field === null ? refused.why : '' }),
    at === 'lost'
      ? h('button', { type: 'button', class: 'btn btn--pri', key: 'again', onClick: () => { desk.checkAgain().catch(broken); } }, tr('Check again'))
      : h('button', { type: 'submit', class: 'btn btn--pri', key: 'send', id: SEND_ID, 'aria-disabled': isLocked ? 'true' : undefined }, tr('Join')),
  );
}

/** @param {{ state: Extract<JoinState, { at: 'joined' }>, offersMail: boolean, copy: import('./secret-text.js').Copy | null }} props */
const Joined = ({ state: { invitation, handle, token, isSignedIn }, offersMail, copy }) => h(
  'div',
  { class: 'login__card' },
  h(Title, { isUsed: true, children: trWith('You joined {project}', { project: h(Shown, { project: invitation }) }) }),
  h('p', {}, trWith('You are {handle} here. This is your token. It is shown once, so keep it in a password manager:', { handle: h('b', {}, handle) })),
  h(Secret, { secret: token, copy }),
  h('p', {}, trWith('It signs you in where you work. In a checkout of the project run {command} and paste it.', {
    command: h('span', { class: 'mono run__command' }, 'yw login'),
  })),
  offersMail && isSignedIn ? h('p', {}, trWith('In a browser you can also sign in with a link sent by mail, once you {set}.', {
    set: h('a', { class: 'lnk lnk--named', href: '/ui/settings#settings-mail' }, tr('confirm your mail address')),
  })) : null,
  isSignedIn
    ? h('a', { class: 'btn btn--pri', href: '/ui/kanban' }, tr('Open the board'))
    : [
      h('p', { key: 'out' }, tr('This browser is not signed in yet. Sign in with the token.')),
      h('a', { class: 'btn btn--pri', key: 'in', href: '/ui/login' }, tr('Sign in')),
    ],
);

/** What stands in the card. @param {{ desk: JoinDesk, offersMail: boolean, copy: import('./secret-text.js').Copy | null, keepsWords: KeepsWords, isUsed: boolean }} props */
function Card({ desk, offersMail, copy, keepsWords, isUsed }) {
  const state = desk.state();
  switch (state.at) {
    case 'reading':
      return h('p', { role: 'status' }, tr('Reading the invitation…'));
    case 'unread':
    case 'over':
      return h(
        'div',
        { class: 'login__card' },
        h(Title, { isUsed, children: tr('Join a project') }),
        h('p', { role: 'status' }, state.why),
        state.at === 'unread' ? h('button', { type: 'button', class: 'btn', onClick: () => { desk.look().catch(broken); } }, tr('Look again')) : null,
      );
    case 'joined':
      return h(Joined, { state, offersMail, copy });
    default:
      return h(JoinForm, { desk, state, keepsWords, isUsed });
  }
}

/**
 * @param {{ desk: JoinDesk, offersMail: boolean, copy: import('./secret-text.js').Copy | null, keepsWords: KeepsWords }} props
 *   `offersMail`: whether the server lets members sign in by mail
 */
export function JoinView({ desk, offersMail, copy, keepsWords }) {
  const used = useRef(false);
  const onFocusIn = () => {
    used.current = true;
  };
  return h('div', { onFocusIn }, h(Card, { desk, offersMail, copy, keepsWords, isUsed: used.current }));
}
