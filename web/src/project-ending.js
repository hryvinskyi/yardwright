// @ts-check
/**
 * The part of the project's page an admin has the project deleted from. Before they ask for it they are
 * told what goes with it, and type which project they mean.
 */

import { AskFirst } from './ask-first.js';
import { Field, Stops } from './kanban-form-parts.js';
import { Lock } from './kanban-form-sending.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { stakeLines } from './project-words.js';
import { SaidLines } from './said-lines.js';
import { Part } from './settings-part.js';
import { tr, trCount } from './translate.js';
import { useMaking } from './use-making.js';

/** @typedef {import('./project-desk.js').ProjectDesk} ProjectDesk */

const PART = Object.freeze({
  id: 'project-end',
  title: tr('Delete this project'),
  says: tr('It is not gone at once. For some days everybody can still read it, and any admin can keep it.'),
});

/** Why the project cannot be deleted yet, while it is not told what goes with it. */
const UNTOLD = Object.freeze({ reading: tr('Reading what goes with it…'), failed: tr('What goes with it could not be read.') });

/** What is said when the page itself went wrong. @param {unknown} error */
const broken = (error) => console.error('yw: the project could not be deleted', error);

/** @param {{ stake: import('./project-gateway.js').Stake }} props */
const Stake = ({ stake }) => [
  h(SaidLines, { key: 'lines', lines: stakeLines(stake) }),
  h('p', { key: 'until' }, trCount(
    'All of it is gone for good in 1 day. Until then it can only be read, and any admin can keep it with the button that stands on every page.',
    'All of it is gone for good in {count} days. Until then it can only be read, and any admin can keep it with the button that stands on every page.',
    stake.days,
  )),
  h('p', { key: 'keeping' }, tr('Keeping it lets people change it again, but gives no time back: claims, slots and worktrees that ran out by then are free.')),
];

/** @param {{ desk: ProjectDesk, slug: string, close: () => void }} props */
function End({ desk, slug, close }) {
  const making = useMaking(close);
  const [stake, setStake] = useState(/** @type {'reading' | 'failed' | import('./project-gateway.js').Stake} */ ('reading'));
  const [typed, setTyped] = useState('');
  const read = () => {
    setStake('reading');
    desk.stake().then((told) => setStake(told ?? 'failed'), broken);
  };
  useLayoutEffect(read, []);
  const untold = typeof stake === 'string' ? UNTOLD[stake] : null;
  const stops = untold ?? (typed.trim() === slug ? null : tr('Type {slug} to delete it.', { slug }));
  return h(AskFirst, {
    title: tr('Delete {slug}', { slug }),
    send: PART.title,
    ends: true,
    stops,
    making,
    submit: () => { making.make(() => desk.end(typed.trim())).catch(broken); },
    close,
    children: [
      h('div', { key: 'stake', class: 'held', 'aria-live': 'polite' }, typeof stake === 'string' ? null : h(Stake, { stake })),
      stake === 'failed' ? h('p', { key: 'again' }, h('button', { type: 'button', class: 'btn btn--small', onClick: read }, tr('Ask again'))) : null,
      h(Lock, {
        key: 'slug',
        busy: making.busy,
        children: h(Field, {
          id: 'end-slug',
          label: tr('Type {slug}', { slug }),
          children: h('input', {
            class: 'input mono',
            id: 'end-slug',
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

/**
 * Once the deletion began the part is gone, whoever began it. The focus goes to the title of the page then,
 * where the person was at the button or in its dialog.
 * @param {{ desk: ProjectDesk, slug: string, title: import('./preact.js').RefObject<HTMLElement | null> }} props
 */
export function Ending({ desk, slug, title }) {
  const [isOpen, setOpen] = useState(false);
  const button = useRef(/** @type {HTMLButtonElement | null} */ (null));
  const isInDialog = useRef(false);
  isInDialog.current = isOpen;
  useLayoutEffect(() => () => {
    if (isInDialog.current || (button.current !== null && button.current === document.activeElement)) {
      // Nothing beside an open dialog takes the focus, and this one closes only after its part is told to go.
      queueMicrotask(() => title.current?.focus());
    }
  }, []);
  return h(
    Part,
    PART,
    h('button', { type: 'button', class: 'btn', ref: button, onClick: () => setOpen(true) }, tr('Delete this project…')),
    isOpen ? h(End, { desk, slug, close: () => setOpen(false) }) : null,
  );
}
