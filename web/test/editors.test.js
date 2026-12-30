// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { EDITORS, editorChoice } from '../src/editors.js';
import { machinePlaces } from '../src/machine-places.js';
import { readSshName } from '../src/ssh-name.js';
import { keepingWindow } from './keeping-window.js';

const PATH = '/work/a b/round #1?.rs';
const IN_PATH = '/work/a%20b/round%20%231%3F.rs';
const IN_QUERY = '%2Fwork%2Fa%20b%2Fround%20%231%3F.rs';

/** @type {Readonly<Record<keyof typeof EDITORS, [string, string]>>} */
const LINKS = {
  vscode: [`vscode://file${IN_PATH}:7`, `vscode://file${IN_PATH}`],
  cursor: [`cursor://file${IN_PATH}:7`, `cursor://file${IN_PATH}`],
  windsurf: [`windsurf://file${IN_PATH}:7`, `windsurf://file${IN_PATH}`],
  zed: [`zed://file${IN_PATH}:7`, `zed://file${IN_PATH}`],
  phpstorm: [`phpstorm://open?file=${IN_QUERY}&line=7`, `phpstorm://open?file=${IN_QUERY}`],
  idea: [`idea://open?file=${IN_QUERY}&line=7`, `idea://open?file=${IN_QUERY}`],
};

/** With a port and without it. @type {Readonly<Record<keyof typeof EDITORS, [string | null, string | null]>>} */
const OVER_SSH = {
  vscode: [null, `vscode://vscode-remote/ssh-remote+alice@build.example.com${IN_PATH}:7`],
  cursor: [null, `cursor://vscode-remote/ssh-remote+alice@build.example.com${IN_PATH}:7`],
  windsurf: [null, null],
  zed: [`zed://ssh/alice@build.example.com:2222${IN_PATH}:7`, `zed://ssh/alice@build.example.com${IN_PATH}:7`],
  phpstorm: [null, null],
  idea: [null, null],
};

test('each editor is given a file at its line, or a folder, whatever signs its path holds', () => {
  const links = Object.fromEntries(Object.entries(EDITORS).map(([id, { linkTo }]) => [id, [linkTo(PATH, 7), linkTo(PATH, null)]]));
  assert.deepEqual(links, LINKS);
});

test('an editor is led to a file on another computer only by an address that it answers to', () => {
  const names = ['alice@build.example.com:2222', 'alice@build.example.com'].map((text) => readSshName(text));
  const links = Object.fromEntries(Object.entries(EDITORS).map(([id, { linkOver }]) => [
    id,
    names.map((at) => (at === null ? null : linkOver(at)?.(PATH, 7) ?? null)),
  ]));
  assert.deepEqual(links, OVER_SSH);
});

test('the editor that the person describes is kept beside another one they choose, and used while what is kept of it holds', () => {
  const { win, local } = keepingWindow();
  const editors = editorChoice(win);
  let heard = 0;
  editors.subscribe(() => {
    heard += 1;
  });
  assert.equal(editors.keepOwn({ name: 'Mine', pattern: 'mine://open?f={path}' }), true);
  assert.equal(editors.editor()?.linkTo('/a b', 3), 'mine://open?f=%2Fa%20b');
  assert.notEqual(heard, 0);
  editors.choose('zed');
  assert.deepEqual([editors.editor()?.name, editors.own()?.name], ['Zed', 'Mine']);
  editors.choose('own');
  for (const kept of ['{"name":"Mine","pattern":"javascript:alert({path})"}', '{"name":"Mine"}', '{"pattern":"mine:{path}"}', '[]', 'not told']) {
    local.setItem('yw.own-editor', kept);
    assert.deepEqual([editors.chosen(), editors.editor()], ['none', null], kept);
  }
});

test('a machine is on this computer until the person names the one it is on, and only for a name that holds', () => {
  const { win, local } = keepingWindow();
  const places = machinePlaces(win);
  const at = readSshName('alice@build.example.com:2222');
  assert.equal(places.at('m-1'), null);
  assert.equal(places.put('m-1', at), true);
  places.put('m-2', readSshName('other'));
  assert.deepEqual([places.at('m-1'), places.at('m-2')?.login, places.at('m-3')], [at, 'other', null]);
  places.put('m-1', null);
  assert.deepEqual([places.at('m-1'), places.at('m-2')?.login], [null, 'other']);
  for (const kept of ['{"m-1":"-oProxyCommand=touch"}', '{"m-1":7}', '[]', 'not told']) {
    local.setItem('yw.machine-places', kept);
    assert.equal(places.at('m-1'), null, kept);
  }
});
