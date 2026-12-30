// @ts-check
/**
 * The pipelines a machine names, the orders of steps a run there can follow: whether the claim form
 * asks for one, which it offers, and why no run can be started with the one chosen. Pure.
 */

import { tr } from './translate.js';

/** @typedef {import('./kanban-control.js').Pipeline} Pipeline */

/**
 * A pipeline to choose, by its name, `null` for the one the machine decides on; what is said of it, and
 * whether it is out of reach.
 * @typedef {{ pipeline: string | null, says: string, out: boolean }} PipelineChoice
 */

/** The pipeline of the usual steps, which every machine has. */
const USUAL = 'feature';

/** How a machine decides on the pipeline of a run that was asked for none. */
const DECIDES = tr('By the item’s label, then by the run settings there, then the usual steps.');

/**
 * Whether a run can follow the pipeline of this name on a machine that names these.
 * @param {readonly Pipeline[]} pipelines
 * @param {string | null} name
 * @returns {boolean}
 */
export const fitsPipeline = (pipelines, name) => pipelines.some((one) => one.name === name && one.why === null);

/**
 * Whether the form asks for a pipeline: the machine names another than the usual one, or one was
 * chosen, which then has to stay in sight.
 * @param {readonly Pipeline[]} pipelines
 * @param {string | null} chosen
 * @returns {boolean}
 */
export const isPipelineChoice = (pipelines, chosen) => chosen !== null || pipelines.some(({ name }) => name !== USUAL);

/**
 * The pipelines to choose from, after what the machine decides by itself. The chosen one stays in reach
 * when it stops fitting, so that it is still what the form holds.
 * @param {readonly Pipeline[]} pipelines
 * @param {string | null} chosen
 * @returns {readonly PipelineChoice[]}
 */
export const pipelineChoices = (pipelines, chosen) => [
  { pipeline: null, says: DECIDES, out: false },
  ...pipelines.map(({ name, title, why }) => ({ pipeline: name, says: title ?? why, out: why !== null && name !== chosen })),
];

/**
 * Why no run can be started with the pipeline chosen on a machine; `null` when one can.
 * @param {Pick<import('./kanban-control.js').Machine, 'host' | 'pipelines'>} machine
 * @param {string | null} chosen
 * @returns {string | null}
 */
export function pipelineStops({ host, pipelines }, chosen) {
  if (chosen === null || fitsPipeline(pipelines, chosen)) {
    return null;
  }
  const why = pipelines.find(({ name }) => name === chosen)?.why ?? tr('{host} names no pipeline {chosen} any more.', { host, chosen });
  return `${why} ${tr('Choose another pipeline.')}`;
}
