// @ts-check
/**
 * The forms about how a run and its pull request go together: another branch for the pull request to go into,
 * and going on from the commits that others pushed. What was changed on GitHub is told as the person saw it when
 * the form opened; when it changes meanwhile, nothing is sent until they saw that too.
 */

import { shortCommit } from './kanban-changes.js';
import { branchesFrom } from './kanban-control.js';
import { driftOf } from './kanban-drift.js';
import { Field, Stops } from './kanban-form-parts.js';
import { runAsk } from './kanban-run-ask.js';
import { RunWays } from './kanban-run-forms.js';
import { AskAgain, Theirs, typedInto } from './kanban-start-parts.js';
import { ownRun } from './kanban-whose.js';
import { h, useLayoutEffect, useState } from './preact.js';
import { tr, trWith } from './translate.js';

/** @typedef {import('./kanban-dialog.js').BodyProps} BodyProps */
/** @typedef {import('./kanban-dialog.js').Fields} Fields */

/** The name of a branch, in a sentence. @param {{ name: string }} props */
const BranchName = ({ name }) => h('b', {}, h(Theirs, { text: name }));

/**
 * What is said of the branches to choose from, by how the question for them stands.
 * @param {import('./kanban-starts.js').StartsKnown} starts
 * @param {string} host
 * @param {() => void} again
 */
function branchesNote({ list: { standing, why }, told }, host, again) {
  if (told !== null) {
    return told.allBranches ? tr('Pick a branch, or type its name.') : tr('Not every branch is in the list. Type the name of another one.');
  }
  return {
    unasked: tr('Type the name of the branch.'),
    asking: tr('Reading the branches on {host}…', { host }),
    told: tr('Type the name of the branch.'),
    failed: [tr('The branches are not read, so type the name.'), ' ', h(Theirs, { text: why ?? '' }), ' ', h(AskAgain, { again })],
  }[standing];
}

/**
 * The branch that a pull request is to go into, out of those a machine names or typed.
 * @param {Pick<BodyProps, 'kanban' | 'starts'> & { on: import('./kanban-control.js').Machine | null, typed: string, type: (typed: string) => void }} props
 */
function TargetField({ kanban, starts, on, typed, type }) {
  useLayoutEffect(() => {
    if (on !== null) {
      kanban.starts.look(on, '');
    }
  }, [on?.listener]);
  useLayoutEffect(() => () => kanban.starts.leave(), []);
  return h(Field, {
    id: 'kb-target',
    label: tr('New target'),
    children: [
      h('input', {
        class: 'input',
        id: 'kb-target',
        name: 'base',
        list: 'kb-targets',
        autocomplete: 'off',
        spellcheck: false,
        'aria-describedby': 'kb-target-note',
        value: typed,
        onInput: typedInto(type),
      }),
      h('datalist', { id: 'kb-targets' }, (starts.told?.branches ?? []).map((name) => h('option', { key: name, value: name }))),
      h('p', { class: 'hint', id: 'kb-target-note', role: 'status' }, on === null ? tr('Type the name of the branch.') : branchesNote(starts, on.host, () => kanban.starts.again('list'))),
    ],
  });
}

/** Why a branch cannot be the new target; `null` when it can. @param {string} typed @param {string | null} base the present one */
function targetStops(typed, base) {
  if (typed.trim() === '') {
    return tr('Name the branch it is to go into.');
  }
  return typed.trim() === base ? tr('The pull request goes into {base} already.', { base }) : null;
}

/**
 * Another target for the pull request of a run: one the person names, or the one that was set on GitHub.
 * @param {BodyProps} props
 * @returns {Fields}
 */
export function useRetarget({ kanban, item, card, pick, control, starts }) {
  const there = driftOf(item, pick)?.target ?? null;
  const [seen] = useState(there);
  const [typed, type] = useState('');
  const base = item?.branches.find(({ ofRun }) => ofRun)?.base ?? null;
  const { host, says, stops: cannot, ways } = runAsk('retarget', card, pick, control, { base: seen ?? typed.trim(), isThere: seen !== null });
  const moved = there === seen ? null : tr('Its target was changed on GitHub after you opened this. Close it and look again.');
  const stops = cannot ?? moved ?? (seen === null ? targetStops(typed, base) : null);
  return {
    stops,
    ...(seen === null ? {} : { send: tr('Go on with it') }),
    fields: [
      seen === null
        ? base === null ? null : h('p', {}, trWith('Its pull request goes into {branch}.', { branch: h(BranchName, { name: base }) }))
        : h('p', {}, base === null
          ? trWith('On GitHub its pull request goes into {branch}.', { branch: h(BranchName, { name: seen }) })
          : trWith('On GitHub its pull request goes into {branch}, and the run keeps to {base}.', { branch: h(BranchName, { name: seen }), base: h(BranchName, { name: base }) })),
      seen === null
        ? h(TargetField, { key: 'target', kanban, starts, on: branchesFrom(control, card === null ? null : ownRun(card)), typed, type })
        : [h('input', { key: 'base', type: 'hidden', name: 'base', value: seen }), h('input', { key: 'moved', type: 'hidden', name: 'moved', value: 'yes' })],
      says === '' ? null : h('p', { class: 'dim' }, says),
      says === '' ? null : h('p', { class: 'dim' }, tr('Checks on GitHub that are tied to its target run with the next commit, not when the target changes.')),
      host === null ? null : h('p', { class: 'run__why' }, trWith('Its machine is {host}.', { host: h('b', {}, host) })),
      h('input', { type: 'hidden', name: 'run', value: pick }),
      h(Stops, { why: stops }),
      h(RunWays, { ways }),
    ],
  };
}

/** A commit that others pushed. @param {{ commit: string }} props */
const Commit = ({ commit }) => h('b', { class: 'mono', title: commit }, shortCommit(commit));

/**
 * Going on from the commits that others pushed, up to the one that the person agreed to.
 * @param {BodyProps} props
 * @returns {Fields}
 */
export function useGoOnFrom({ item, card, pick, control }) {
  const now = driftOf(item, pick)?.head ?? null;
  const [seen, setSeen] = useState(now);
  const { host, says, stops: cannot, ways } = runAsk('go_on_from', card, pick, control, seen === null ? {} : { head: seen });
  const isOther = now !== null && now !== seen;
  const gone = now === null ? tr('Its branch shows no commit that the run did not push. Close this and look again.') : null;
  const stops = cannot ?? gone ?? (isOther ? tr('Its branch shows another commit now, {commit}.', { commit: shortCommit(now) }) : null);

  /** The button goes with the press, so the focus moves to the one that sends. @param {Event} event */
  const agree = ({ currentTarget }) => {
    if (currentTarget instanceof HTMLElement) {
      const send = currentTarget.closest('form')?.querySelector('button[type="submit"]');
      if (send instanceof HTMLElement) {
        send.focus();
      }
    }
    setSeen(now);
  };

  return {
    stops,
    fields: [
      seen === null ? null : h('p', {}, trWith('Its branch on GitHub is at {commit}, which the run did not push. You agree to that commit and everything before it.', { commit: h(Commit, { commit: seen }) })),
      says === '' ? null : h('p', { class: 'dim' }, says),
      host === null ? null : h('p', { class: 'run__why' }, trWith('Its machine is {host}.', { host: h('b', {}, host) })),
      h('input', { type: 'hidden', name: 'run', value: pick }),
      h('input', { type: 'hidden', name: 'head', value: seen ?? '' }),
      h(Stops, { why: stops }),
      cannot === null && isOther ? h('div', { class: 'acts' }, h('button', { type: 'button', class: 'mini', onClick: agree }, tr('Agree to that one'))) : null,
      h(RunWays, { ways }),
    ],
  };
}
