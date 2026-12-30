// @ts-check
/**
 * Which agent goes on after the words a person writes, and in which session: a button that says it, and
 * the choices it opens.
 */

import { ChoiceRows } from './kanban-choice-rows.js';
import { ToRun } from './kanban-claim-agents.js';
import { choiceOf, wishEntries } from './kanban-tell-wish.js';
import { h, useLayoutEffect, useRef, useState } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-tell-wish.js').Wish} Wish */
/** @typedef {import('./kanban-tell-wish.js').Choice} Choice */
/** @typedef {import('./kanban-tell-wish.js').ChoicePart} ChoicePart */

/** The part with the choices, as the button that opens it names it. */
const CHOICES = 'kb-tell-choices';

/** What takes the focus in each part. @type {Readonly<Record<ChoicePart, string>>} */
const FIRST = Object.freeze({ session: 'input[type="checkbox"]', agents: 'input[type="radio"]:checked' });

/**
 * What is asked for in a form.
 * @param {{ ground: import('./kanban-tell-wish.js').Ground, begun: Wish, advised: number, keep: () => void, write: () => void }} given
 *   `begun` is what the form begins with, and `advised` how often the person took the advice to start a new
 *   session; `keep` keeps the form as it is drawn, and `write` puts the focus on its text
 */
export function useWish({ ground, begun, advised, keep, write }) {
  const [chosen, choose] = useState(begun);
  const [open, setOpen] = useState(false);
  const [asked, ask] = useState(/** @type {{ part: ChoicePart } | null} */ (null));
  // The agents chosen last stay in the list once they are given up, so that it does not go from under the
  // keyboard.
  const last = useRef(begun.agents);
  last.current = chosen.agents ?? last.current;
  const choice = choiceOf(chosen, ground, last.current);
  const entries = wishEntries(choice.wish);
  const wished = entries.map(([, value]) => value).join(' ');
  const seen = useRef({ wished, advised });
  useLayoutEffect(() => {
    if (seen.current.wished !== wished) {
      seen.current.wished = wished;
      keep();
    }
  }, [wished]);
  useLayoutEffect(() => {
    if (seen.current.advised !== advised) {
      seen.current.advised = advised;
      choose((before) => ({ ...before, newSession: true }));
      setOpen(true);
      write();
    }
  }, [advised]);
  return {
    choice,
    chosen,
    choose,
    entries,
    open,
    asked,
    turn: () => setOpen(!open),
    /** Opens the choices, or leaves them open, with the focus on a part of them. @param {ChoicePart} part */
    show: (part) => {
      setOpen(true);
      ask({ part });
    },
  };
}

/** Whether the run can be asked for anything. @param {Choice} choice */
const isOffered = ({ agents, session }) => agents !== null || session !== null;

/**
 * Says which agent goes on and in which session, and opens the choice of them.
 * @param {{ choice: Choice, open: boolean, turn: () => void, disabled: boolean }} props
 */
export const WishButton = ({ choice, open, turn, disabled }) => (isOffered(choice)
  ? h('button', { type: 'button', class: 'mini', 'aria-expanded': String(open), 'aria-controls': CHOICES, disabled, onClick: turn }, choice.label)
  : null);

/**
 * The choices, while they are open, and what was left out of them.
 * @param {{
 *   choice: Choice, chosen: Wish, choose: (wish: Wish) => void, open: boolean, asked: { part: ChoicePart } | null, disabled: boolean,
 * }} props `asked` is the part that a person asked for last: it takes the focus once
 */
export function WishChoices({ choice, chosen, choose, open, asked, disabled }) {
  const { agents, session, leftOut } = choice;
  const box = useRef(/** @type {HTMLFieldSetElement | null} */ (null));
  const shown = useRef(asked);
  useLayoutEffect(() => box.current?.scrollIntoView({ block: 'nearest' }), [open]);
  useLayoutEffect(() => {
    if (asked === null || shown.current === asked) {
      return;
    }
    shown.current = asked;
    const first = box.current?.querySelector(FIRST[asked.part]);
    if (first instanceof HTMLElement) {
      first.focus();
    }
  }, [asked]);
  return [
    leftOut === '' ? null : h('p', { class: 'hint', role: 'status' }, leftOut),
    !open || !isOffered(choice) ? null : h(
      'fieldset',
      { class: 'choices tell__wish', ref: box, id: CHOICES, disabled },
      session === null ? null : h(
        'label',
        { class: 'choice' },
        h('input', {
          type: 'checkbox',
          checked: session.checked,
          disabled: session.fixed,
          onInput: () => choose({ ...chosen, newSession: !session.checked }),
        }),
        h('span', {}, h('b', {}, tr('In a new session')), h('small', {}, session.words)),
      ),
      agents === null || agents.rows.length === 0 ? null : h(ChoiceRows, {
        legend: tr('Which agent goes on'),
        name: 'which_agents',
        rows: agents.rows.map(({ agents: asked, ...row }) => ({
          ...row,
          value: asked === null ? 'same' : `named ${asked.profile ?? ''}`,
          choose: () => choose({ ...chosen, agents: asked }),
        })),
      }),
      agents === null || agents.obstacle === null ? null : h('p', { class: 'hint' }, agents.obstacle.words, h(ToRun, { remedy: agents.obstacle.remedy })),
    ),
  ];
}
