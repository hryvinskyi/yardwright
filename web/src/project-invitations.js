// @ts-check
/**
 * The part of the project's page with the invitations somebody can join with. An admin makes one and is
 * shown its link once, whatever became of the mail, and takes one back that nobody used yet.
 */

import { AskFirst } from './ask-first.js';
import { clockText } from './clock-text.js';
import { SendButton } from './connection-view.js';
import { ChoiceRows } from './kanban-choice-rows.js';
import { filledWith } from './kanban-filled.js';
import { Field } from './kanban-form-parts.js';
import { Lock, Refusal, entriesOf } from './kanban-form-sending.js';
import { h, useState } from './preact.js';
import { mailText } from './project-words.js';
import { Part } from './settings-part.js';
import { ShownOnce } from './shown-once.js';
import { tr } from './translate.js';
import { useMaking } from './use-making.js';

/** @typedef {import('./project-desk.js').ProjectDesk} ProjectDesk */
/** @typedef {import('./project-gateway.js').Invitation} Invitation */
/** @typedef {import('./project-gateway.js').Invited} Invited */
/** @typedef {import('./project-gateway.js').Role} Role */

const PART = Object.freeze({ id: 'project-invitations', title: tr('Invitations'), says: tr('A link that lets one person join. It works once, for 7 days.') });

/** Where the focus goes when the row it was on is gone. */
const INVITE_ID = 'project-invite';

/** What each role lets somebody do who joins with it. @type {readonly { value: Role, title: string, says: readonly string[] }[]} */
const ROLES = [
  { value: 'member', title: tr('Member'), says: [tr('They take items and work on them.')] },
  { value: 'admin', title: tr('Admin'), says: [tr('Whoever opens the link first manages the project: its people, their tokens, its name and its end.')] },
];

/** What is said when the page itself went wrong. @param {unknown} error */
const broken = (error) => console.error('yw: the invitations could not be changed', error);

/** Until when somebody can join. @param {Date} until */
const untilText = (until) => tr('until {time}', { time: clockText(until, new Date()) });

/** @param {{ desk: ProjectDesk, sendsMail: boolean, onInvited: (invited: Invited) => void, close: () => void }} props */
function Invite({ desk, sendsMail, onInvited, close }) {
  const making = useMaking(() => {});
  const [role, setRole] = useState(/** @type {Role} */ ('member'));
  return h(AskFirst, {
    title: tr('Invite somebody'),
    send: tr('Make the link'),
    making,
    submit: ({ currentTarget }) => {
      if (!(currentTarget instanceof HTMLFormElement)) {
        return;
      }
      const email = filledWith(entriesOf(currentTarget)).text('email');
      making.make(async () => {
        const answer = await desk.invite({ role, email });
        if (answer.kind === 'refused') {
          return answer.why;
        }
        onInvited(answer.value);
        return '';
      }).catch(broken);
    },
    close,
    children: h(Lock, {
      busy: making.busy,
      children: [
        h(ChoiceRows, {
          key: 'role',
          legend: tr('What they are here'),
          name: 'role',
          rows: ROLES.map((row) => ({ ...row, out: false, on: row.value === role, choose: () => setRole(row.value) })),
        }),
        sendsMail ? h(Field, {
          key: 'email',
          id: 'invite-email',
          label: tr('Mail the link to'),
          hint: tr('Leave it empty to give them the link yourself.'),
          children: h('input', { class: 'input', id: 'invite-email', name: 'email', type: 'email', autocomplete: 'off', 'aria-describedby': 'invite-email-hint' }),
        }) : null,
      ],
    }),
  });
}

/** What goes with the link of an invitation. @param {{ invited: Invited }} props */
const LinkGoes = ({ invited: { invitation: { role, until, mailedTo }, mail } }) => [
  mail === null || mailedTo === null ? null : h('p', { key: 'mail' }, mailText(mail, mailedTo)),
  h('p', { key: 'goes' }, role === 'admin'
    ? tr('Whoever opens it first can join as an admin, {until}. Then it works no more.', { until: untilText(until) })
    : tr('Whoever opens it first can join as a member, {until}. Then it works no more.', { until: untilText(until) })),
];

/**
 * @param {{ one: Invitation, isBusy: boolean, withdraw: () => void }} props
 */
const Row = ({ one: { role, by, until, mailedTo }, isBusy, withdraw }) => {
  const whose = mailedTo ?? tr('By link');
  return [
    h('span', { class: 'present__who' }, h('b', {}, whose), role === 'admin' ? h('span', { class: 'tag' }, tr('Admin')) : null),
    h('span', { class: 'r' }, tr('by {by} · {until}', { by, until: untilText(until) })),
    h(SendButton, { type: 'button', class: 'btn btn--small', 'aria-disabled': isBusy ? 'true' : undefined, onClick: withdraw }, tr('Withdraw')),
  ];
};

/**
 * The part itself is there for whoever may change something. A dialog that is open stays when they may
 * not any more: the link in it is shown nowhere else.
 * @param {{
 *   desk: ProjectDesk,
 *   project: import('./project-gateway.js').Project,
 *   mayChange: boolean,
 *   copy: import('./secret-text.js').Copy | null,
 *   linkWith: (secret: string) => string,
 * }} props
 */
export function Invitations({ desk, project: { invitations, sendsMail }, mayChange, copy, linkWith }) {
  const [open, setOpen] = useState(/** @type {'invite' | Invited | null} */ (null));
  const [said, setSaid] = useState('');
  const close = () => setOpen(null);
  const { busy, why, make } = useMaking(() => document.getElementById(INVITE_ID)?.focus());

  /** @param {number} id */
  const withdraw = (id) => {
    if (busy) {
      return;
    }
    setSaid('');
    make(async () => {
      const answer = await desk.withdraw(id);
      if (answer.kind === 'refused') {
        return answer.why;
      }
      setSaid(answer.value === null ? tr('The invitation is withdrawn.') : tr('{name} joined with it before it was withdrawn.', { name: answer.value }));
      return '';
    }).catch(broken);
  };

  return [
    mayChange ? h(
      Part,
      { ...PART, key: 'part' },
      invitations.length === 0
        ? h('p', { class: 'hint', key: 'none' }, tr('Nobody is invited now.'))
        : h('ul', { class: 'rowlist present', key: 'open', 'aria-labelledby': PART.id }, invitations.map((one) => h(
          'li',
          { key: one.id },
          h(Row, { one, isBusy: busy, withdraw: () => withdraw(one.id) }),
        ))),
      h('p', { class: 'form-stops', role: 'status', key: 'said' }, said),
      h(Refusal, { key: 'why', why }),
      h('button', {
        type: 'button',
        class: 'btn',
        id: INVITE_ID,
        key: 'invite',
        onClick: () => {
          setSaid('');
          setOpen('invite');
        },
      }, tr('Invite…')),
    ) : null,
    open === 'invite' ? h(Invite, { key: 'form', desk, sendsMail, onInvited: setOpen, close }) : null,
    open === null || open === 'invite' ? null : h(ShownOnce, {
      key: 'link',
      title: tr('The link of the invitation'),
      secret: linkWith(open.secret),
      copy,
      close,
      children: h(LinkGoes, { invited: open }),
    }),
  ];
}
