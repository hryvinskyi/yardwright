import assert from 'node:assert/strict';
import { test } from 'node:test';

import { isPipelineChoice, pipelineChoices, pipelineStops } from '../src/kanban-pipelines.js';
import { machine } from './kanban-sample.js';

/** @typedef {import('../src/kanban-control.js').Machine['pipelines']} Pipelines */

const UNFIT = 'Its description does not fit.';
const usual = /** @type {const} */ ({ name: 'feature', title: 'Feature', why: null, answerOnly: false });
const plan = /** @type {const} */ ({ name: 'plan', title: 'A plan first', why: null, answerOnly: false });
const broken = /** @type {const} */ ({ name: 'bug', title: null, why: UNFIT, answerOnly: false });
const research = /** @type {const} */ ({ name: 'research', title: 'An answer', why: null, answerOnly: true });
const NO_PULL = 'There gh is not signed in, so a run could not open its pull request.';

test('a pipeline is asked for where the machine names another than the usual one, and where one was chosen', () => {
  const asks = (/** @type {Pipelines} */ pipelines, /** @type {string | null} */ chosen = null) => isPipelineChoice(pipelines, chosen);
  assert.equal(asks([]), false, 'a machine that says nothing');
  assert.equal(asks([usual]), false);
  assert.equal(asks([broken, usual]), true, 'one that does not fit is shown too');
  assert.equal(asks([usual], 'plan'), true, 'the choice made stays in sight');
});

test('what the machine decides is offered first; a pipeline that does not fit is out of reach and says why, unless it is the chosen one', () => {
  assert.deepEqual(pipelineChoices(machine({ pipelines: [broken, usual, plan] }), null), [
    { pipeline: null, says: 'By the item’s label, then by the run settings there, then the usual steps.', out: false },
    { pipeline: 'bug', says: UNFIT, out: true },
    { pipeline: 'feature', says: 'Feature', out: false },
    { pipeline: 'plan', says: 'A plan first', out: false },
  ]);
  assert.equal(pipelineChoices(machine({ pipelines: [broken, usual] }), 'bug')[1]?.out, false);
});

test('no run is started with a pipeline the machine no longer offers, and the words say which way it is gone', () => {
  const stops = (/** @type {string | null} */ chosen) => pipelineStops(machine({ pipelines: [usual, broken] }), chosen);
  assert.equal(stops(null), null);
  assert.equal(stops('feature'), null);
  assert.equal(stops('bug'), `${UNFIT} Choose another pipeline.`);
  assert.equal(stops('plan'), 'alice-mac names no pipeline plan any more. Choose another pipeline.');
});

test('where a machine cannot open pull requests, a run starts only by a pipeline that ends with an answer', () => {
  const signedOut = machine({ lacks: ['forge_sign_in'], pipelines: [broken, plan, research] });
  assert.deepEqual(pipelineChoices(signedOut, null), [
    { pipeline: null, says: NO_PULL, out: false },
    { pipeline: 'bug', says: UNFIT, out: true },
    { pipeline: 'plan', says: NO_PULL, out: true },
    { pipeline: 'research', says: 'An answer', out: false },
  ]);
  assert.equal(pipelineChoices(signedOut, 'research')[0]?.out, true, 'the machine may decide on one that opens a pull request');
  assert.equal(pipelineStops(signedOut, 'research'), null);
  for (const chosen of [null, 'plan']) {
    assert.equal(pipelineStops(signedOut, chosen), `${NO_PULL} Choose a pipeline that ends with an answer, or another machine.`);
  }
});
