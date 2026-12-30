// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { readSshName, sshCommand, sshText } from '../src/ssh-name.js';

test('a host is reached as ssh takes it, with the user and the port that are named', () => {
  for (const [typed, command] of /** @type {const} */ ([
    ['build.example.com', 'ssh build.example.com'],
    ['alice@build_1', 'ssh alice@build_1'],
    ['alice@192.0.2.7:1', 'ssh -p 1 alice@192.0.2.7'],
    ['build:65535', 'ssh -p 65535 build'],
  ])) {
    const name = readSshName(typed);
    assert.ok(name !== null, typed);
    assert.deepEqual([sshCommand(name), sshText(name)], [command, typed]);
  }
});

test('nothing is taken for a name that would mean something else in a command or in an address', () => {
  for (const typed of [
    '',
    '-oProxyCommand=touch',
    'alice@-build',
    '-l@build',
    'build -v',
    'build;ls',
    'build/../home',
    'build%2Fhome',
    'alice@bob@build',
    '@build',
    'alice@',
    'build:',
    'build:0',
    'build:65536',
    'build:22:22',
    '[2001:db8::1]',
    'build\n',
    'будинок',
    'b'.repeat(256),
  ]) {
    assert.equal(readSshName(typed), null, JSON.stringify(typed));
  }
  assert.notEqual(readSshName('b'.repeat(255)), null);
});
