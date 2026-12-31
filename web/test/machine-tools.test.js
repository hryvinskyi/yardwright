// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { parseToolsAnswer } from '../src/machine-tools.js';
import { ContractError } from '../src/shape.js';
import { DOCS, TRACKER, reviews, stands, variable, works } from './machine-tools-sample.js';

test('what agents are given is read agent by agent, and what only the file shows is told apart from nothing', () => {
  const agents = [
    works(null, [variable('LOG_LEVEL', '')], ['tracker']),
    reviews(null, []),
    works('quick', [], [], { environment: 'in_file', takes_no_variables: 'Delta', takes_no_servers: 'Delta' }),
  ];
  assert.deepEqual(parseToolsAnswer({ tools: { stands: stands({ agents, made: ['tools-1'] }) } }), {
    kind: 'stands',
    standing: {
      servers: [
        { name: 'tracker', is: { kind: 'program', command: './bin/tracker-tools', arguments: ['--quiet'] } },
        { name: 'docs', is: { kind: 'address', url: 'https://docs.example.com/mcp', headers: [{ name: 'Authorization', variable: 'DOCS_KEY' }] } },
      ],
      agents: [
        { profile: null, role: 'implementer', variables: [{ name: 'LOG_LEVEL', value: '' }], servers: ['tracker'], takesNoVariables: null, takesNoServers: null },
        { profile: null, role: 'reviewer', variables: [], servers: null, takesNoVariables: null, takesNoServers: null },
        { profile: 'quick', role: 'implementer', variables: null, servers: [], takesNoVariables: 'Delta', takesNoServers: 'Delta' },
      ],
      digest: 'a'.repeat(64),
      made: ['tools-1'],
    },
  });
  const read = parseToolsAnswer({ tools: { stands: stands({ servers: 'in_file' }) } });
  assert.equal(read.kind === 'stands' && read.standing.servers, null);
});

test('why nothing is shown or changed is read, and a place without what it has no need of', () => {
  const runs = [{ run: 'r-1', why: 'holds_variable' }, { run: 'r-2', why: 'holds_server' }, { run: 'r-3', why: 'led_by_an_older_yw' }];
  for (const [answer, read] of /** @type {const} */ ([
    ['not_understood', { kind: 'closed', why: 'not_understood' }],
    [{ tools: { closed: 'no_file' } }, { kind: 'closed', why: 'no_file' }],
    [{ tools: { closed: 'unusable' } }, { kind: 'closed', why: 'unusable' }],
    [{ tools: { refused: 'linked' } }, { kind: 'refused', refusal: { is: 'linked' } }],
    [{ tools: { refused: 'not_written' } }, { kind: 'refused', refusal: { is: 'not_written' } }],
    [{ tools: { refused: { runs_at_work: { runs } } } }, { kind: 'refused', refusal: { is: 'runs_at_work', runs } }],
    [
      { tools: { refused: { field: { place: { part: 'agents', row: 0, field: 'header_variable', item: 2 }, why: 'not_taken' } } } },
      { kind: 'refused', refusal: { is: 'field', place: { part: 'agents', row: 0, field: 'header_variable', item: 2 }, why: 'not_taken' } },
    ],
    [
      { tools: { refused: { field: { place: { part: 'form' }, why: 'large' } } } },
      { kind: 'refused', refusal: { is: 'field', place: { part: 'form', row: null, field: null, item: null }, why: 'large' } },
    ],
  ])) {
    assert.deepEqual(parseToolsAnswer(answer), read);
  }
  const changed = parseToolsAnswer({ tools: { refused: { changed: stands({ servers: { rows: [] }, agents: [] }) } } });
  assert.deepEqual(changed, { kind: 'refused', refusal: { is: 'changed', standing: { servers: [], agents: [], digest: 'a'.repeat(64), made: [] } } });
});

test('what this page does not know is refused by its path, without the words that stand there', () => {
  const SECRET = 'hunter2';
  /** @param {object} agent */
  const ofAgent = (agent) => ({ tools: { stands: stands({ agents: [{ ...works(null, [], []), ...agent }] }) } });
  /** @param {unknown} is */
  const ofServer = (is) => ({ tools: { stands: stands({ servers: { rows: [TRACKER, { ...DOCS, is }] } }) } });
  /** @param {object} place */
  const ofPlace = (place) => ({ tools: { refused: { field: { place, why: 'empty' } } } });
  for (const [answer, path] of /** @type {const} */ ([
    [ofAgent({ environment: { rows: [{ name: 'LOG_LEVEL', value: [SECRET] }] } }), '$.tools.stands.agents[0].environment.rows[0].value'],
    [ofAgent({ environment: { [SECRET]: [] } }), '$.tools.stands.agents[0].environment'],
    [ofAgent({ agent: { role: SECRET } }), '$.tools.stands.agents[0].agent.role'],
    [ofServer({ [SECRET]: {} }), '$.tools.stands.servers.rows[1].is'],
    [ofServer({ program: { command: './bin/docs', arguments: SECRET } }), '$.tools.stands.servers.rows[1].is.program.arguments'],
    [ofPlace({ part: SECRET }), '$.tools.refused.field.place.part'],
    [ofPlace({ part: 'agents', row: 0, field: SECRET }), '$.tools.refused.field.place.field'],
    [{ tools: { refused: { field: { place: { part: 'form' }, why: SECRET } } } }, '$.tools.refused.field.why'],
    [{ tools: { refused: { runs_at_work: { runs: [{ run: 'r-1', why: SECRET }] } } } }, '$.tools.refused.runs_at_work.runs[0].why'],
    [{ [SECRET]: {} }, '$'],
  ])) {
    assert.throws(() => parseToolsAnswer(answer), (/** @type {unknown} */ error) => {
      assert.ok(error instanceof ContractError);
      assert.equal(error.path, path);
      assert.ok(!error.message.includes(SECRET), path);
      return true;
    });
  }
});
