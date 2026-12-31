// @ts-check
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { test } from 'node:test';

import { byHand } from '../src/kanban-conflicts.js';
import { runAsk } from '../src/kanban-run-ask.js';
import { quoted } from '../src/shell-words.js';
import { RUN, card, claim, known, run } from './kanban-sample.js';

/** What a shell hands to a program that stands for git and yw, one word a line. @param {string} command */
const heard = (command) => execFileSync('/bin/sh', ['-c', `said() { printf '%s\\n' "$@"; }; git() { said "$@"; }; yw() { said "$@"; }; ${command}`], { encoding: 'utf8' })
  .split('\n').slice(0, -1);

test('a shell gets a name as it is written, whatever signs it has', () => {
  for (const name of ["it's", "'", 'fix/$(id)', '`id`', '$HOME', 'a;id', 'a(b)', 'two words', 'a\\b', 'a"b', 'a*']) {
    assert.deepEqual(heard(`said ${quoted(name)}`), [name]);
  }
});

const HOSTILE = "fix/$(id)'`id`;id";

test('the commands for conflicts settled by hand run nothing that the names of the branches say', () => {
  const commands = byHand({ branch: HOSTILE, base: `rel/${HOSTILE}` }).map(({ command }) => command);
  assert.deepEqual(commands.map(heard), [
    ['fetch', 'origin', 'switch', '--detach', `origin/${HOSTILE}`, 'merge', `origin/rel/${HOSTILE}`],
    ['push', 'origin', `HEAD:refs/heads/${HOSTILE}`],
  ]);
});

test('the command that changes the target of a run names the branch chosen, and runs nothing that its name says', () => {
  const waits = card({ column: 'needs_you', claim: claim({ byRun: true }), run: run({ state: 'waiting_for_person' }) });
  const { ways } = runAsk('retarget', waits, RUN, known([]), { base: HOSTILE });
  assert.deepEqual(heard(ways.at(-1)?.command ?? ''), ['run', 'retarget', RUN, '--base', HOSTILE]);
});
