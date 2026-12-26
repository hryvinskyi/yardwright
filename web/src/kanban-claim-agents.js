// @ts-check
/**
 * Where a claim puts an item in the hands of the person's agents: on which of their machines, and
 * which agents there.
 */

import { isChoice, pairChoices, pairWords } from './kanban-pairs.js';
import { onMachine } from './kanban-start.js';
import { h, useRef } from './preact.js';

/** @typedef {import('./kanban-start.js').Offer} Offer */
/** @typedef {import('./kanban-start.js').Chosen} Chosen */

/**
 * What to run on a machine so that it can be chosen, after the words that say why it cannot.
 * @param {{ remedy: import('./kanban-start.js').Remedy | null }} props
 */
export const ToRun = ({ remedy }) => (remedy === null
  ? null
  : [` ${remedy.words} `, h('span', { class: 'mono run__command' }, remedy.command)]);

/**
 * The machines that listen, for the agents to work on. One that does not fit is out of reach and says
 * why.
 * @param {{ machines: Offer['machines'], chosen: Chosen, choose: (chosen: Chosen) => void }} props
 */
export const Machines = ({ machines, chosen, choose }) => h(
  'fieldset',
  { class: 'choices' },
  h('legend', {}, 'On which machine'),
  machines.map(({ machine, fits, note, remedy }) => h(
    'label',
    { class: 'choice', key: machine.listener },
    h('input', {
      type: 'radio',
      name: 'listener',
      value: machine.listener,
      checked: fits && chosen.who === 'agents' && chosen.machine?.listener === machine.listener,
      disabled: !fits || chosen.who !== 'agents',
      onChange: () => choose(onMachine(chosen, machine)),
    }),
    h('span', {}, h('b', {}, `${machine.host} · ${machine.repository}`), note === null ? null : h('small', {}, note, h(ToRun, { remedy }))),
  )),
);

/**
 * Which agents do the work on the machine chosen, where there is a choice; who they are, where it
 * names one pair of them that a run can work with. Once there was a choice it stays in sight, so that
 * taking the last one there is does not take it from under the keyboard.
 * @param {{ pairs: import('./kanban-control.js').Machine['agents'], chosen: Chosen, choose: (chosen: Chosen) => void }} props
 */
export function WhichAgents({ pairs, chosen, choose }) {
  const offered = useRef(false);
  offered.current ||= isChoice(pairs, chosen.profile);
  if (!offered.current) {
    const [usual] = pairs;
    return usual === undefined || usual.why !== null
      ? null
      : h('div', { class: 'hint' }, pairWords(usual).map((line) => h('p', { key: line }, line)));
  }
  return h(
    'fieldset',
    { class: 'choices' },
    h('legend', {}, 'Which agents'),
    pairChoices(pairs, chosen.profile).map(({ profile, says, out }) => h(
      'label',
      { class: 'choice', key: profile ?? '' },
      h('input', {
        type: 'radio',
        name: 'profile',
        value: profile ?? '',
        checked: chosen.profile === profile,
        disabled: out,
        onChange: () => choose({ ...chosen, profile }),
      }),
      h('span', {}, h('b', {}, profile ?? 'As the machine is set'), says.map((line) => h('small', { key: line }, line))),
    )),
  );
}
