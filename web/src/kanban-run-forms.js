// @ts-check
/**
 * The forms about a run of the viewer's: stopping it, having it go on, and bringing its base in. Each
 * names the machine the run works on; while that machine cannot be asked, it says why and what to run
 * there instead.
 */

import { withSignsShown } from './hidden-signs.js';
import { Stops } from './kanban-form-parts.js';
import { runAsk } from './kanban-run-ask.js';
import { h } from './preact.js';
import { trWith } from './translate.js';

/** What to run on the machine of a run instead. @param {{ ways: import('./kanban-run-ask.js').RunAsk['ways'] }} props */
export const RunWays = ({ ways }) => ways.map(({ words, command }) => h('p', { class: 'hint', key: words }, `${words} `, h('span', { class: 'mono run__command' }, withSignsShown(command))));

/**
 * The fields of a form about the run it was opened for.
 * @param {import('./kanban-run-ask.js').RunAsking} kind
 * @returns {(props: import('./kanban-dialog.js').BodyProps) => import('./kanban-dialog.js').Fields}
 */
export const aboutRun = (kind) => ({ card, pick, control }) => {
  const { host, says, stops, ways } = runAsk(kind, card, pick, control);
  return {
    stops,
    fields: [
      says === '' ? null : h('p', { class: 'dim' }, says),
      host === null ? null : h('p', { class: 'run__why' }, trWith('Its machine is {host}.', { host: h('b', {}, host) })),
      h('input', { type: 'hidden', name: 'run', value: pick }),
      h(Stops, { why: stops }),
      h(RunWays, { ways }),
    ],
  };
};
