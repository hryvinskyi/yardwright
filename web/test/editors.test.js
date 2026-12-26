// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { EDITORS } from '../src/editors.js';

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

test('each editor is given a file at its line, or a folder, whatever signs its path holds', () => {
  const links = Object.fromEntries(Object.entries(EDITORS).map(([id, { linkTo }]) => [id, [linkTo(PATH, 7), linkTo(PATH, null)]]));
  assert.deepEqual(links, LINKS);
});
