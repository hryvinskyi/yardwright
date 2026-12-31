// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { problemReport } from '../src/problem-report.js';

const ABOUT = { release: '1.4.0', browser: 'Some Browser 7 & more', versions: [] };

test('the makers of yw get the text with the page a report is written on', () => {
  const { text, taker, address } = problemReport({ ...ABOUT, support: undefined });
  assert.equal(taker, 'makers');
  assert.equal(new URL(address).searchParams.get('body'), text);
  assert.match(text, /yw 1\.4\.0\n.*Some Browser 7 & more/);
});

test('the page of an operator is opened as they named it', () => {
  const support = 'https://support.example.com/new?about=yw';
  const { taker, address } = problemReport({ ...ABOUT, support });
  assert.deepEqual([taker, address], ['operator', support]);
});

test('the versions of the machines that listen are filled in, each once', () => {
  const { text } = problemReport({ ...ABOUT, support: undefined, versions: ['1.4.0', '1.3.2', '1.4.0'] });
  assert.match(text, /yw on my computers: 1\.3\.2, 1\.4\.0$/);
});
