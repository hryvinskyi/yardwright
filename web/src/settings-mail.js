// @ts-check
/** The part of the settings where the person says to which mail address a link goes that signs them in. */

import { clockText } from './clock-text.js';
import { SendButton } from './connection-view.js';
import { isFocusLost } from './focus-lost.js';
import { filledWith } from './kanban-filled.js';
import { Field } from './kanban-form-parts.js';
import { Lock, Refusal, entriesOf } from './kanban-form-sending.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { Opened } from './settings-opened.js';
import { Part } from './settings-part.js';
import { tr, trWith } from './translate.js';
import { useMaking } from './use-making.js';

/** @typedef {import('./mail-desk.js').MailDesk} MailDesk */
/** @typedef {import('./mail-address.js').MailAddress} MailAddress */
/** @typedef {import('./mail-address.js').Standing} Standing */

/**
 * A change of the address: whether one is on its way, and what sends one. All parts of the part share it, since
 * what a change was refused for stays said when the form that sent it is gone with the answer.
 * @typedef {{ busy: boolean, change: (change: () => Promise<string>) => void }} Changing
 */

/** What everything in the part is given. @typedef {{ desk: MailDesk, mail: MailAddress, changing: Changing }} Given */

const PART = Object.freeze({
  id: 'settings-mail',
  title: tr('Signing in by mail'),
  says: tr('A link sent to your mail address can sign you in here, without your token. Once you confirm the address, yw also writes there when something waits for you. The server keeps it for this project.'),
});

/** What is said when the page itself went wrong. @param {unknown} error */
const broken = (error) => console.error('yw: the mail address could not be changed', error);

/** @param {string} address */
const bold = (address) => h('b', {}, address);

/** Why the person cannot change it as they are signed in now, with the way to be able to. */
const SignInFirst = () => h('p', {}, trWith('An address is set, and allowed to sign you in, only within 15 minutes after you signed in. So nobody does it in a browser that you left open. {again}', {
  again: h('a', { class: 'lnk lnk--named', href: '/ui/login', 'data-sign-in': '' }, tr('Sign in again')),
}));

/**
 * A form of one field.
 * @param {object} props
 * @param {string} props.name
 * @param {string} props.label
 * @param {string} props.hint
 * @param {Readonly<Record<string, unknown>>} props.attributes of the field
 * @param {string} props.button
 * @param {(typed: string) => Promise<string>} props.send why it was refused; empty when it was not
 * @param {Changing} props.changing
 * @param {() => void} [props.onCancel]
 */
function OneField({ name, label, hint, attributes, button, send, changing: { busy, change }, onCancel }) {
  const id = `mail-${name}`;
  /** @param {SubmitEvent} event */
  const onSubmit = (event) => {
    event.preventDefault();
    if (event.currentTarget instanceof HTMLFormElement) {
      const typed = filledWith(entriesOf(event.currentTarget)).text(name);
      change(() => send(typed));
    }
  };
  return h(
    'form',
    { class: 'settings__form', onSubmit, 'aria-label': label },
    h(Lock, {
      busy,
      children: h(Field, {
        id, label, hint, children: h('input', { ...attributes, id, name, required: true, 'aria-describedby': `${id}-hint` }),
      }),
    }),
    h(
      'div',
      { class: 'acts' },
      h(SendButton, { type: 'submit', class: 'btn btn--pri', disabled: busy }, button),
      onCancel === undefined ? null : h('button', { type: 'button', class: 'btn', disabled: busy, onClick: onCancel }, tr('Cancel')),
    ),
  );
}

/** @param {{ desk: MailDesk, changing: Changing, address: string, onCancel?: () => void }} props `address` stands in the field already */
const AddressForm = ({ desk, changing, address, onCancel }) => h(OneField, {
  name: 'address',
  label: tr('Mail address'),
  hint: tr('A code goes there, which you type here next.'),
  attributes: { class: 'input', type: 'email', autocomplete: 'email', defaultValue: address },
  button: tr('Send me a code'),
  send: desk.set,
  changing,
  onCancel,
});

/** Another address in place of the one there is. @param {Given & { button: string }} props */
const Another = ({ desk, mail: { address, state }, changing, button }) => h(Opened, {
  button,
  name: tr('Another address'),
  shown: (close) => [
    state === 'confirmed' ? h('p', { key: 'goes' }, trWith('{address} goes as soon as you ask for the code: nothing more is sent there, and it signs you in no more.', { address: bold(address) })) : null,
    h(AddressForm, { key: 'form', desk, changing, address: state === 'confirmed' ? '' : address, onCancel: close }),
  ],
});

/** Whether the address goes for good. @param {Given} props */
const Remove = ({ desk, mail: { address }, changing: { busy, change } }) => h(Opened, {
  button: tr('Remove the address…'),
  name: tr('Remove the address?'),
  shown: (close) => [
    h('p', { key: 'goes' }, trWith('Nothing more is sent to {address}: no link to sign in, and no message of yw.', { address: bold(address) })),
    h(
      'div',
      { key: 'acts', class: 'acts' },
      h(SendButton, { type: 'button', class: 'btn btn--bad', disabled: busy, onClick: () => change(desk.remove) }, tr('Remove it')),
      h('button', { type: 'button', class: 'btn', disabled: busy, onClick: close }, tr('Cancel')),
    ),
  ],
});

/** Whether a link sent to the address signs the person in. @param {Given} props */
function SignsIn({ desk, mail: { address, signsIn, mayChange }, changing: { busy, change } }) {
  // What the person chose, until the server has answered.
  const [chosen, setChosen] = useState(/** @type {boolean | null} */ (null));
  const choose = async () => {
    setChosen(!signsIn);
    try {
      return await (signsIn ? desk.disallow() : desk.allow(address));
    } finally {
      setChosen(null);
    }
  };
  return [
    h(
      'label',
      { class: 'check', key: 'signs-in' },
      h('input', {
        type: 'checkbox',
        checked: chosen ?? signsIn,
        disabled: busy || !(signsIn || mayChange),
        'aria-describedby': 'mail-signs-in-hint',
        onChange: () => change(choose),
      }),
      tr('Sign me in with a link sent to this address'),
    ),
    h('p', { class: 'hint', id: 'mail-signs-in-hint', key: 'hint' }, tr('Whoever reads mail there can sign in as you then. When you turn it off, browsers that are signed in stay so. A new token from an admin signs you out of all of them.')),
  ];
}

/** What stands in the part, by how the address stands. @type {Readonly<Record<Standing, (props: Given) => import('./preact.js').ComponentChildren>>} */
const STANDS = Object.freeze({
  none: ({ desk, mail, changing }) => (mail.mayChange ? h(AddressForm, { desk, changing, address: '' }) : h(SignInFirst, {})),
  pending: ({ desk, mail, changing }) => [
    h('p', { key: 'sent' }, trWith('A code went to {address}. It is good until {time}.', {
      address: bold(mail.address), time: mail.until === null ? '' : clockText(mail.until, new Date()),
    })),
    h(OneField, {
      key: 'code',
      name: 'code',
      label: tr('The code from the mail'),
      hint: tr('If none came, look among the spam too.'),
      attributes: { class: 'input mono', autocomplete: 'one-time-code', autocapitalize: 'characters', spellcheck: false },
      button: tr('Confirm the address'),
      send: desk.confirm,
      changing,
    }),
    mail.mayChange ? h(Another, { key: 'another', desk, mail, changing, button: tr('Another code or address…') }) : h(SignInFirst, { key: 'first' }),
    h(Remove, { key: 'remove', desk, mail, changing }),
  ],
  confirmed: ({ desk, mail, changing }) => [
    h('p', { key: 'is' }, trWith('{address} is confirmed.', { address: bold(mail.address) })),
    h(SignsIn, { key: 'signs-in', desk, mail, changing }),
    mail.mayChange ? h(Another, { key: 'another', desk, mail, changing, button: tr('Another address…') }) : h(SignInFirst, { key: 'first' }),
    h(Remove, { key: 'remove', desk, mail, changing }),
  ],
  broken: ({ desk, mail, changing }) => [
    h('p', { key: 'is' }, trWith('Mail did not reach {address}, so nothing more is sent there. Set it again once it works, or set another one.', { address: bold(mail.address) })),
    mail.mayChange ? h(AddressForm, { key: 'form', desk, changing, address: mail.address }) : h(SignInFirst, { key: 'first' }),
    h(Remove, { key: 'remove', desk, mail, changing }),
  ],
});

/** @param {{ desk: MailDesk, mail: MailAddress }} props */
function Stands({ desk, mail }) {
  const { busy, why, make } = useMaking(() => {});
  const box = useRef(/** @type {HTMLDivElement | null} */ (null));
  const stands = `${mail.state} ${mail.address} ${mail.until?.getTime()}`;
  const offers = `${stands} ${mail.mayChange}`;
  const before = useRef(offers);
  const wasBusy = useRef(busy);
  // What the person presses is locked while the change is on its way, and has the focus no more.
  const isPersonHere = wasBusy.current || (box.current?.contains(document.activeElement) ?? false);
  useLayoutEffect(() => {
    wasBusy.current = busy;
  }, [busy]);
  // What had the focus is gone once the address stands otherwise, or may be changed no more.
  useLayoutEffect(() => {
    if (busy || before.current === offers) {
      return;
    }
    before.current = offers;
    if (isPersonHere && isFocusLost()) {
      const inputs = Array.from(box.current?.querySelectorAll('input') ?? []);
      (inputs.find((input) => !input.disabled) ?? box.current)?.focus();
    }
  }, [busy, offers]);
  const changing = {
    busy,
    change: (/** @type {() => Promise<string>} */ change) => {
      if (!busy) {
        make(change).catch(broken);
      }
    },
  };
  return h(
    'div',
    { class: 'settings__mail', ref: box, tabIndex: -1, role: 'group', 'aria-label': PART.title },
    h(Refusal, { why }),
    h(STANDS[mail.state], { key: stands, desk, mail, changing }),
  );
}

/** The part, once something is known of the address. @param {{ desk: MailDesk }} props */
export function Mail({ desk }) {
  const { isFailed, mail } = desk.known();
  if (mail === null && !isFailed) {
    return null;
  }
  return h(
    Part,
    PART,
    isFailed ? h(
      'p',
      { role: 'status' },
      tr('How your address stands could not be read.'),
      ' ',
      h('button', { type: 'button', class: 'btn btn--small', onClick: () => { desk.read().catch(broken); } }, tr('Look again')),
    ) : null,
    mail === null ? null : h(Stands, { desk, mail }),
  );
}
