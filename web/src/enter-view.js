// @ts-check
/** What the page that signs a browser in with a link shows: whom the link signs in, and the word to wait for. */

import { isInAlready } from './enter-desk.js';
import { GivesUp, Title } from './entry-card.js';
import { filledWith } from './kanban-filled.js';
import { Lock, Refusal, entriesOf } from './kanban-form-sending.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { Shown } from './project-look.js';
import { calledText } from './project-words.js';
import { tr, trWith } from './translate.js';

/** @typedef {import('./enter-desk.js').EnterDesk} EnterDesk */
/** @typedef {import('./enter-desk.js').EnterState} EnterState */
/** @typedef {import('./enter-desk.js').Entrant} Entrant */
/** @typedef {import('./enter-words.js').Source} Source */
/** @typedef {import('./entry-card.js').KeepsWords} KeepsWords */

const SEND_ID = 'enter-send';

/** The command that makes such a link. */
const Command = () => h('span', { class: 'mono run__command' }, 'yw open');

/** What is said when the page itself went wrong. @param {unknown} error */
const broken = (error) => console.error('yw: signing in failed', error);

/** When to go on with a link that came from there, and when not. @param {{ by: Source }} props */
const Care = ({ by }) => h('p', {}, by === 'mail'
  ? tr('Go on only if you asked for the link yourself, where you sign in. With the link of somebody else, you would work here as them.')
  : trWith('Go on only if you made the link yourself just now, with {command}. With the link of somebody else, you would work here as them.', { command: h(Command, {}) }));

/** Whom the link signs in, of whom the person chooses one. @param {{ members: readonly Entrant[], chosen: Entrant | null, choose: (one: Entrant) => void }} props */
const Choice = ({ members, chosen, choose }) => h(
  'fieldset',
  { class: 'choices' },
  h('legend', {}, tr('This link signs you in to more than one project. Choose where to go on:')),
  members.map((one) => h(
    'label',
    { class: 'choice', key: `${one.slug}/${one.member}` },
    h('input', { type: 'radio', name: 'entrant', required: true, checked: one === chosen, onInput: () => choose(one) }),
    h('span', {}, h(Shown, { project: one }), h('small', {}, calledText(one.who))),
  )),
);

/** @param {{ desk: EnterDesk, state: Extract<EnterState, { at: 'form' | 'entering' }>, keepsWords: KeepsWords, isUsed: boolean }} props */
function EnterForm({ desk, state, keepsWords, isUsed }) {
  const { at, entry } = state;
  const { by, members, signedIn } = entry;
  const [only, ...others] = members;
  const [chosen, choose] = useState(others.length === 0 && only !== undefined ? only : null);
  const refused = at === 'form' ? state.refused : null;
  const isLocked = at !== 'form';
  useLayoutEffect(() => {
    if (refused !== null) {
      document.getElementById(SEND_ID)?.focus();
    }
  }, [refused]);

  /** @param {SubmitEvent} event */
  const onSubmit = (event) => {
    event.preventDefault();
    if (isLocked || chosen === null || !(event.currentTarget instanceof HTMLFormElement)) {
      return;
    }
    desk.enter(chosen, filledWith(entriesOf(event.currentTarget)).text('agrees') !== '').catch(broken);
  };

  return h(
    'form',
    { class: 'login__card', onSubmit },
    others.length === 0 && chosen !== null
      ? [
        h(Title, { key: 'title', isUsed, children: trWith('Sign in to {project}', { project: h(Shown, { project: chosen }) }) }),
        h('p', { key: 'who' }, trWith('This link signs this browser in as {name}.', { name: h('b', {}, calledText(chosen.who)) })),
      ]
      : [
        h(Title, { key: 'title', isUsed, children: tr('Sign in') }),
        h(Lock, { key: 'who', busy: isLocked, children: h(Choice, { members, chosen, choose }) }),
      ],
    h(Care, { by }),
    signedIn === null || chosen === null || isInAlready(chosen, signedIn) ? null : h(Lock, {
      busy: isLocked,
      children: h(GivesUp, { key: `agrees-${signedIn.member}`, signedIn, losesWords: keepsWords(signedIn.member) }),
    }),
    h('p', { class: 'form-stops', role: 'status' }, isLocked ? tr('Signing in…') : null),
    h(Refusal, { why: refused ?? '' }),
    h('button', { type: 'submit', class: 'btn btn--pri', id: SEND_ID, 'aria-disabled': isLocked ? 'true' : undefined }, tr('Sign in')),
  );
}

/** What a press on the way out of a link of no use does. @param {Source} by @param {boolean} mayBeIn */
const actText = (by, mayBeIn) => {
  if (mayBeIn) {
    return tr('Open the page');
  }
  return by === 'mail' ? tr('Go to the page to sign in') : tr('Sign in with your token');
};

/**
 * Where the way out leads: to `next`, which asks whoever is not signed in to do so, and to the page to sign in
 * itself where the person needs another link from there, as they may be signed in here already.
 * @param {Source} by
 * @param {boolean} mayBeIn
 * @param {string} next
 */
const wayOut = (by, mayBeIn, next) => (by === 'mail' && !mayBeIn ? `/ui/login?next=${encodeURIComponent(next)}` : next);

/**
 * Why nobody signs in from here.
 * @param {{ state: Extract<EnterState, { at: 'over' }>, next: string, isUsed: boolean }} props
 */
const Over = ({ state: { by, why, warning, mayBeIn }, next, isUsed }) => h(
  'div',
  { class: 'login__card' },
  h(Title, { isUsed, children: tr('Sign in') }),
  h('p', { role: 'status' }, why, by === 'mail' ? null : [' ', trWith('For another link, run {command} again.', { command: h(Command, {}) })]),
  warning === null ? null : h('p', {}, warning),
  h('a', { class: 'btn', href: wayOut(by, mayBeIn, next) }, actText(by, mayBeIn)),
);

/** What stands in the card. @param {{ desk: EnterDesk, next: string, keepsWords: KeepsWords, isUsed: boolean }} props */
function Card({ desk, next, keepsWords, isUsed }) {
  const state = desk.state();
  switch (state.at) {
    case 'reading':
      return h('p', { role: 'status' }, tr('Reading the link…'));
    case 'leaving':
      return h('p', { role: 'status' }, tr('You are signed in. The page opens…'));
    case 'unread':
      return h(
        'div',
        { class: 'login__card' },
        h(Title, { isUsed, children: tr('Sign in') }),
        h('p', { role: 'status' }, state.why),
        h('button', { type: 'button', class: 'btn', onClick: () => { desk.look().catch(broken); } }, tr('Look again')),
      );
    case 'over':
      return h(Over, { state, next, isUsed });
    default:
      return h(EnterForm, { desk, state, keepsWords, isUsed });
  }
}

/** @param {{ desk: EnterDesk, next: string, keepsWords: KeepsWords }} props `next`: the page that the link leads to */
export function EnterView({ desk, next, keepsWords }) {
  const used = useRef(false);
  const onFocusIn = () => {
    used.current = true;
  };
  return h('div', { onFocusIn }, h(Card, { desk, next, keepsWords, isUsed: used.current }));
}
