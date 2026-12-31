// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { faultsOf } from '../texts/faults.js';
import { foundIn } from '../texts/found-in.js';
import { untranslatedIn } from '../texts/stays.js';

test('the texts of a script are found as they are said, and so are those that are not translated', () => {
  const found = foundIn(`
    // tr('In a comment')
    tr('Don\\'t wait'); tr("a {b}", { b }); trOf('an editor', 'Name'); trCount('One run', '{count} runs', runs.length);
    tr(words); tr(\`Runs on \${host}\`);
    h('p', { class: 'hint of-run' }, 'Nothing to show yet.', \`Runs on \${host}\`, \`\${handle} is removed\`);
  `);
  assert.deepEqual(found.texts, ["Don't wait", 'a {b}', 'Name [an editor]', '{count} runs']);
  assert.deepEqual(found.counted, ['{count} runs']);
  assert.equal(found.unread.length, 2);
  assert.deepEqual(found.outside, ['Nothing to show yet.', 'Runs on ${host}', '${handle} is removed']);
});

test('neither a command nor a quote in a pattern is taken for a text, and what stands after them is found', () => {
  const { outside } = foundIn("run(`yw run stop ${run}`); at(/[`'\"]+/, 'open'); say(half / whole, ' Nothing was sent.');");
  assert.deepEqual(outside, [' Nothing was sent.']);
});

test('a text of a script that is not translated is a fault, unless it is said to stay as it is in that script', () => {
  const stays = 'What I did:';
  assert.deepEqual(untranslatedIn('problem-report.js', ['Escape', stays, 'Server: yw 1', 'Browser: b', 'What I expected:', 'What happened:']), []);
  assert.deepEqual(untranslatedIn('any-other.js', ['Escape', stays]), ['not translated: What I did:']);
  assert.ok(untranslatedIn('problem-report.js', []).includes('said to stay as it is, and not in it: What I did:'));
});

test('a language is held to the texts of the scripts, to their values and to its own amounts', () => {
  const found = {
    texts: ['Save', 'on {host}', '{count} runs', '{count} files', 'the slots {slots}', 'Cancel'],
    counted: ['{count} runs', '{count} files', 'the slots {slots}'],
  };
  const texts = {
    Save: 'Зберегти',
    'on {host}': 'на {name}',
    '{count} runs': { one: '{count} прогін', few: '{count} прогони', many: '{count} прогонів' },
    '{count} files': '{count} файлів',
    'the slots {slots}': { one: 'слот {slots}', few: 'слоти {slots}', many: 'слоти {slots}', other: 'слоти {slots}' },
    Close: 'Закрити',
  };
  assert.deepEqual(faultsOf('uk', texts, found), [
    'not translated: Cancel',
    'lacks an amount or a value: on {host}',
    'lacks an amount or a value: {count} runs',
    'has one text for all amounts: {count} files',
    'goes by an amount that it does not tell: the slots {slots}',
    'in no script: Close',
  ]);
});
