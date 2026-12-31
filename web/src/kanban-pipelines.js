// @ts-check
/**
 * The pipelines a machine names, the orders of steps a run there can follow: whether the claim form
 * asks for one, which it offers, and why no run can be started with the one chosen. Pure.
 */

import { lackOf } from './kanban-lacks.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-control.js').Pipeline} Pipeline */
/** @typedef {Pick<import('./kanban-control.js').Machine, 'host' | 'lacks' | 'pipelines'>} Machine */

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
 * Why no run by a pipeline can start on a machine; `null` when one can. One that may open a pull request needs what
 * the machine lacks, and so does a run whose pipeline the machine decides on.
 * @param {Machine} machine
 * @param {Pipeline | null} pipeline
 * @returns {string | null}
 */
const whyNone = (machine, pipeline) => pipeline?.why ?? (pipeline?.answerOnly === true ? null : lackOf(machine)?.says ?? null);

/**
 * Whether a run by the pipeline of this name can start on a machine.
 * @param {Machine} machine
 * @param {string | null} name
 * @returns {boolean}
 */
export const fitsPipeline = (machine, name) => machine.pipelines.some((one) => one.name === name && whyNone(machine, one) === null);

/**
 * Whether a run by some pipeline can start on a machine.
 * @param {Machine} machine
 * @returns {boolean}
 */
export const startsSome = (machine) => whyNone(machine, null) === null || machine.pipelines.some(({ name }) => fitsPipeline(machine, name));

/**
 * Whether the form asks for a pipeline: the machine names another than the usual one, or one was
 * chosen, which then has to stay in sight.
 * @param {readonly Pipeline[]} pipelines
 * @param {string | null} chosen
 * @returns {boolean}
 */
export const isPipelineChoice = (pipelines, chosen) => chosen !== null || pipelines.some(({ name }) => name !== USUAL);

/**
 * The pipelines to choose from, after what the machine decides by itself. One that no run can start by says why
 * and is out of reach. The chosen one stays in reach when it stops fitting, so that it is still what the form
 * holds.
 * @param {Machine} machine
 * @param {string | null} chosen
 * @returns {readonly PipelineChoice[]}
 */
export function pipelineChoices(machine, chosen) {
  /** @type {(pipeline: Pipeline | null, says: string) => PipelineChoice} */
  const choice = (pipeline, says) => {
    const name = pipeline?.name ?? null;
    const why = whyNone(machine, pipeline);
    return { pipeline: name, says: why ?? says, out: why !== null && name !== chosen };
  };
  return [choice(null, DECIDES), ...machine.pipelines.map((one) => choice(one, one.title ?? one.why))];
}

/**
 * Why no run can be started with the pipeline chosen on a machine, and what to choose; `null` when one can.
 * @param {Machine} machine
 * @param {string | null} chosen
 * @returns {string | null}
 */
export function pipelineStops(machine, chosen) {
  const { host, pipelines } = machine;
  const pipeline = pipelines.find(({ name }) => name === chosen) ?? null;
  if (chosen !== null && pipeline === null) {
    return `${tr('{host} names no pipeline {chosen} any more.', { host, chosen })} ${tr('Choose another pipeline.')}`;
  }
  const why = whyNone(machine, pipeline);
  if (why === null) {
    return null;
  }
  return `${why} ${lackOf(machine) === null ? tr('Choose another pipeline.') : tr('Choose a pipeline that ends with an answer, or another machine.')}`;
}
