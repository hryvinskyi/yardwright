// @ts-check
/**
 * Where a claim puts an item in the hands of the person's agents: on which of their machines, which
 * agents there, and by which pipeline.
 */

import { ChoiceRows } from './kanban-choice-rows.js';
import { isChoice, pairChoices, pairWords, titleOf } from './kanban-pairs.js';
import { isPipelineChoice, pipelineChoices } from './kanban-pipelines.js';
import { onMachine } from './kanban-start-choice.js';
import { h, useRef } from './preact.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-start.js').Offer} Offer */
/** @typedef {import('./kanban-start-choice.js').Chosen} Chosen */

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
  h('legend', {}, tr('On which machine')),
  machines.map(({ machine, fits, note, remedy }) => h(
    'label',
    { class: 'choice', key: machine.listener },
    h('input', {
      type: 'radio',
      name: 'listener',
      value: machine.listener,
      checked: fits && chosen.who === 'agents' && chosen.machine?.listener === machine.listener,
      disabled: !fits || chosen.who !== 'agents',
      onInput: () => choose(onMachine(chosen, machine)),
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
  return h(ChoiceRows, {
    legend: tr('Which agents'),
    name: 'profile',
    rows: pairChoices(pairs, chosen.profile).map(({ profile, says, out }) => ({
      value: profile ?? '',
      title: titleOf(profile),
      says,
      out,
      on: chosen.profile === profile,
      choose: () => choose({ ...chosen, profile }),
    })),
  });
}

/**
 * Which steps a run on the chosen machine follows, where there is a choice. Once there was one it stays
 * in sight, so that it does not go from under the keyboard. A pipeline no run can follow is out of
 * reach and says why.
 * @param {{ pipelines: import('./kanban-control.js').Machine['pipelines'], chosen: Chosen, choose: (chosen: Chosen) => void }} props
 */
export function WhichPipeline({ pipelines, chosen, choose }) {
  const offered = useRef(false);
  offered.current ||= isPipelineChoice(pipelines, chosen.pipeline);
  return !offered.current ? null : h(ChoiceRows, {
    legend: tr('Which pipeline'),
    name: 'pipeline',
    rows: pipelineChoices(pipelines, chosen.pipeline).map(({ pipeline, says, out }) => ({
      value: pipeline ?? '',
      title: pipeline ?? tr('As the machine decides'),
      says: [says],
      out,
      on: chosen.pipeline === pipeline,
      choose: () => choose({ ...chosen, pipeline }),
    })),
  });
}
