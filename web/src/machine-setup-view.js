// @ts-check
/**
 * What is open for a machine in the settings while the person changes how its runs work: the wait for its
 * answer, why it told nothing, or the form.
 */

import { LISTEN } from './kanban-control.js';
import { Refusal } from './kanban-form-sending.js';
import { MachineForm, NoForm, NotSaved, WITHOUT_FILE, unheardWhile } from './machine-form-view.js';
import { Agents } from './machine-setup-agents.js';
import { isNewToOlder, placesOf } from './machine-setup-form.js';
import { Branches, PullRequests, Steps } from './machine-setup-look.js';
import { fileSays } from './machine-setup-words.js';
import { h } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./machine-setup-desk.js').SetupDesk} SetupDesk */
/** @typedef {import('./machine-setup-desk.js').Card} Card */
/** @typedef {import('./machine-setup-desk.js').Unsaved} Unsaved */

const OBSTACLES = Object.freeze({ ...unheardWhile(LISTEN), ...WITHOUT_FILE });

/** Which runs are in the way of a change, and what a person does about them. @type {Readonly<Record<import('./machine-setup.js').InTheWay, { words: string, advice: string }>>} */
const IN_THE_WAY = Object.freeze({
  described: {
    words: tr('These runs began with a text that tells why the change is made, and would not go on without it'),
    advice: tr('Wait until each has opened its pull request and works no more, or stop them.'),
  },
  led_by_an_older_yw: {
    words: tr('An older yw leads these runs, and they would not go on after the change'),
    advice: tr('Wait until they are over, or stop them.'),
  },
});

/** Why the form was not saved. @param {{ unsaved: Unsaved, isShown: boolean }} props */
const Why = ({ unsaved, isShown }) => {
  if (unsaved.is === 'runs_at_work') {
    const { words, advice } = IN_THE_WAY[unsaved.why];
    return h(Refusal, { why: tr('Not saved. {words}: {runs}. {advice}', { words, runs: unsaved.runs.join(', '), advice }) });
  }
  const obstacle = unsaved.is === 'unknown' || unsaved.is === 'unheard' || unsaved.is === 'closed' ? OBSTACLES[unsaved.why] : null;
  return h(NotSaved, { unsaved, isShown, obstacle, command: LISTEN });
};

/**
 * What is open for a machine.
 * @param {{ id: string, listener: string, card: Card, desk: SetupDesk, hasTools: boolean }} props `hasTools` is whether
 *   the page has a form for what the agents of that machine are given
 */
export function MachineSetup({ id, listener, card, desk, hasTools }) {
  const close = () => desk.close(listener);
  if (card.kind !== 'form') {
    return h(NoForm, {
      kind: card.kind,
      obstacle: card.kind === 'reading' ? null : OBSTACLES[card.why],
      waits: tr('Asking the machine how its runs work…'),
      again: () => desk.again(listener),
      close,
    });
  }
  const { form, unsaved } = card;
  const refused = unsaved?.is === 'field' ? unsaved : null;
  const filling = {
    id,
    form,
    says: fileSays(form, hasTools),
    refused,
    hasTools,
    type: (/** @type {(typed: import('./machine-setup-form.js').Typed) => import('./machine-setup-form.js').Typed} */ change) => desk.type(listener, change),
  };
  return h(MachineForm, {
    id,
    label: tr('How runs work there'),
    says: tr('Kept in .git/yw/run.toml of that checkout. A change holds for the runs that begin next, also for those started in its terminal. The limits and the remotes are changed in that file alone, and the commands in a form of their own.'),
    card,
    refused,
    isNewToOlder: isNewToOlder(form),
    why: unsaved === null ? null : h(Why, { unsaved, isShown: refused !== null && placesOf(form.typed).includes(refused.place) }),
    save: () => desk.save(listener),
    close,
    children: [h(Agents, { filling }), h(Steps, { filling }), h(PullRequests, { filling }), h(Branches, { filling })],
  });
}
