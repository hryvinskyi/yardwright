// @ts-check
/** What the page that signs a browser in with a link shows: whom the link signs in, and the word to wait for. */

import { GivesUp, Title } from './entry-card.js';
import { filledWith } from './kanban-filled.js';
import { Lock, Refusal, entriesOf } from './kanban-form-sending.js';
import { h, useLayoutEffect, useRef } from './preact.js';
import { Shown } from './project-look.js';
import { calledText } from './project-words.js';
import { tr, trWith } from './translate.js';

/** @typedef {import('./enter-desk.js').EnterDesk} EnterDesk */
/** @typedef {import('./enter-desk.js').EnterState} EnterState */
/** @typedef {import('./entry-card.js').KeepsWords} KeepsWords */

const SEND_ID = 'enter-send';

/** The command that makes such a link. */
const Command = () => h('span', { class: 'mono run__command' }, 'yw open');

/** What is said when the page itself went wrong. @param {unknown} error */
const broken = (error) => console.error('yw: signing in failed', error);

/** @param {{ desk: EnterDesk, state: Extract<EnterState, { at: 'form' | 'entering' }>, keepsWords: KeepsWords, isUsed: boolean }} props */
function EnterForm({ desk, state, keepsWords, isUsed }) {
  const { at, entry } = state;
  const { signedIn, who } = entry;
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
    if (isLocked || !(event.currentTarget instanceof HTMLFormElement)) {
      return;
    }
    desk.enter(filledWith(entriesOf(event.currentTarget)).text('agrees') !== '').catch(broken);
  };

  return h(
    'form',
    { class: 'login__card', onSubmit },
    h(Title, { isUsed, children: trWith('Sign in to {project}', { project: h(Shown, { project: entry }) }) }),
    h('p', {}, trWith('This link signs this browser in as {name}.', { name: h('b', {}, calledText(who)) })),
    h('p', {}, trWith('Go on only if you made the link yourself just now, with {command}. With the link of somebody else, you would work here as them.', { command: h(Command, {}) })),
    signedIn === null ? null : h(Lock, {
      busy: isLocked,
      children: h(GivesUp, { key: `agrees-${signedIn.member}`, signedIn, losesWords: keepsWords(signedIn.member) }),
    }),
    h('p', { class: 'form-stops', role: 'status' }, isLocked ? tr('Signing in…') : null),
    h(Refusal, { why: refused ?? '' }),
    h('button', { type: 'submit', class: 'btn btn--pri', id: SEND_ID, 'aria-disabled': isLocked ? 'true' : undefined }, tr('Sign in')),
  );
}

/**
 * Why nobody signs in from here. The page that the link leads to asks whoever is not signed in for a token.
 * @param {{ state: Extract<EnterState, { at: 'over' }>, next: string, isUsed: boolean }} props
 */
const Over = ({ state: { why, warning, mayBeIn }, next, isUsed }) => h(
  'div',
  { class: 'login__card' },
  h(Title, { isUsed, children: tr('Sign in') }),
  h('p', { role: 'status' }, why, ' ', trWith('For another link, run {command} again.', { command: h(Command, {}) })),
  warning === null ? null : h('p', {}, warning),
  h('a', { class: 'btn', href: next }, mayBeIn ? tr('Open the page') : tr('Sign in with your token')),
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
