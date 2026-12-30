// @ts-check
/**
 * What the window of a run says of the session whose steps it shows: what it is called, that what a person
 * writes is heard in another one, or that the run has no such session.
 */

import { sessionPicked } from './kanban-filled.js';
import { Anchor } from './kanban-parts.js';
import { pathOf } from './kanban-paths.js';
import { sessionTitle } from './kanban-run-sessions.js';
import { h, useLayoutEffect, useRef } from './preact.js';
import { tr, trWith } from './translate.js';

/** @typedef {import('./kanban-item.js').Run} Run */
/** @typedef {import('./kanban-run-sessions.js').Chosen} Chosen */
/** @typedef {import('./kanban-store.js').Kanban} Kanban */

/** What the run is called and what the session of it is, in full. @param {{ run: Run, chosen: Chosen }} props */
export function Names({ run, chosen }) {
  const session = chosen.kind === 'one' ? sessionTitle(run, chosen.session.number) : null;
  return run.name === null && session === null
    ? null
    : h('p', { class: 'session__name' }, run.name === null ? null : h('b', {}, run.name), run.name === null || session === null ? null : ' · ', session);
}

/** The way to call the chosen session something. @param {{ kanban: Kanban, item: number, run: Run, chosen: Chosen }} props */
export const NameIt = ({ kanban, item, run, chosen }) => (chosen.kind === 'one'
  ? h('button', { type: 'button', class: 'mini', onClick: () => kanban.ask('name-session', item, sessionPicked(run.run, chosen.session.number)) }, tr('Name this session…'))
  : null);

/**
 * Where the person is heard while they read a session the agent is not in. The focus of a form to go back
 * stays here when the button that opened it went with it.
 * @param {{ kanban: Kanban, item: number, run: Run }} props
 */
export function HeardElsewhere({ kanban, item, run }) {
  const box = useRef(/** @type {HTMLDivElement | null} */ (null));
  const isAsking = kanban.state().asked?.ask === 'go-back';
  const wasAsking = useRef(isAsking);
  useLayoutEffect(() => {
    if (wasAsking.current && !isAsking && document.activeElement === document.body) {
      box.current?.focus();
    }
    wasAsking.current = isAsking;
  }, [isAsking]);
  return run.agentSession === null ? null : h(
    'div',
    { class: 'tell', ref: box, tabIndex: -1 },
    h(
      'p',
      { class: 'hint' },
      trWith('The agent is in {session} now, and hears you there.', {
        session: h(Anchor, {
          link: { href: pathOf({ item, part: { run: run.run, session: run.agentSession.number, helper: null } }), outside: false },
          open: kanban.open,
          class: 'mini',
          children: sessionTitle(run, run.agentSession.number),
        }),
      }),
    ),
  );
}

/** What stands in place of the steps of a session that the run does not have. @param {{ kanban: Kanban, item: number, run: Run, number: number }} props */
export const NoSuchSession = ({ kanban, item, run, number }) => h(
  'div',
  { class: 'notice-page' },
  h('h2', { tabIndex: -1 }, tr('This run has no session {number}.', { number })),
  h('p', {}, h(Anchor, {
    link: { href: pathOf({ item, part: { run: run.run, helper: null } }), outside: false },
    open: kanban.open,
    class: 'btn',
    children: tr('All steps of this run'),
  })),
);
