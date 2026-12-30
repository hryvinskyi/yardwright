// @ts-check
/**
 * Which files of a run's pull request conflict, unfolded at its branch: what the machine says of it, and the
 * two ways to settle it, by an agent or by hand.
 */

import { withSignsShown } from './hidden-signs.js';
import { byHand, conflictWords, lookingFor } from './kanban-conflicts.js';
import { Unanswered } from './kanban-machine-view.js';
import { Theirs } from './kanban-start-parts.js';
import { h } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-parts.js').Children} Children */

/** How the branch of a run and its base are called in a sentence and in a command. @typedef {{ branch: string, base: string }} Names */

/**
 * The commands of a person who settles it.
 * @param {{ names: Names, copy: (text: string, said: string) => void }} props
 */
const ByHand = ({ names, copy }) => [
  h('p', { key: 'or' }, tr('Or settle them yourself:')),
  h('div', { key: 'steps', class: 'steps-by-hand' }, byHand(names).map(({ words, command }) => h(
    'div',
    { key: words },
    h('p', { class: 'dim' }, words),
    h('p', { class: 'steps-by-hand__one' }, h('code', { class: 'mono' }, withSignsShown(command)), h('button', { type: 'button', class: 'mini', onClick: () => copy(command, tr('Command copied.')) }, tr('Copy'))),
  ))),
  h('p', { key: 'then', class: 'dim' }, tr('If your remote is not called origin, write its name there. Once the machine sees your commit on GitHub, “Go on from your commits…” appears here.')),
];

/**
 * @param {{
 *   run: string,
 *   host: string | null,
 *   told: import('./kanban-ask-desk.js').Told<import('./kanban-machine-answer.js').Conflicts>,
 *   names: Names | null,
 *   waits: boolean,
 *   bring: (() => void) | null,
 *   look: () => void,
 *   copy: (text: string, said: string) => void,
 * }} props `names` are not known while nobody measured the branch, `waits` says whether the pull request waits for
 *   the person, and `bring` opens the form that has the agent bring the base in, where that can be asked for
 */
export function ConflictsView({ run, host, told: { status, says, answer }, names, waits, bring, look, copy }) {
  const base = names?.base ?? tr('its base');
  const isKnown = status === 'reading' || status === 'shown';
  const words = answer === null ? null : conflictWords(answer, base);
  const isLooking = status === 'reading' || answer?.standing === 'reckoning';
  return h(
    'section',
    { class: 'files-on', 'aria-label': tr('Conflicts') },
    isKnown
      ? h('p', { role: 'status' }, h(Theirs, { text: words === null || (isLooking && !words.isClash) ? lookingFor(base) : words.says }))
      : h(Unanswered, { why: status, host, command: `yw run conflicts ${run}`, needsNew: true, says }),
    words === null || !isKnown ? null : [
      words.names.length === 0 ? null : h('ul', { key: 'files', class: 'conflicting' }, words.names.map((name) => h('li', { key: name, class: 'mono' }, h(Theirs, { text: name })))),
      words.more === null ? null : h('p', { key: 'more', class: 'dim' }, words.more),
      !words.isClash ? null : waits
        ? [
          bring === null ? null : h('p', { key: 'agent' }, tr('An agent can settle the conflicts:'), ' ', h('button', { type: 'button', class: 'mini', onClick: bring }, tr('Bring the base in…'))),
          names === null ? null : h(ByHand, { key: 'hand', names, copy }),
        ]
        : h('p', { key: 'later', class: 'dim' }, tr('The run is at work. Once its pull request waits for you, the base can be brought in from here.')),
    ],
    // The button stays while the machine is asked, so that a press on it does not lose the focus.
    h('div', { class: 'acts' }, h('button', {
      type: 'button',
      class: 'mini',
      'aria-disabled': isLooking && isKnown ? 'true' : undefined,
      onClick: () => {
        if (!isLooking || !isKnown) {
          look();
        }
      },
    }, tr('Look again'))),
  );
}
