// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { stopOf } from '../src/machine-tools-bounds.js';
import {
  argumentsIn, argumentsText, asksNothing, formOf, isNewToOlder, isShown, placeOf, ticksOf, wantedOf, withGiven, withHeader, withHeaderWords,
  withServer, withServerWords, withVariable, withVariableWords, withoutHeader, withoutServer, withoutVariable,
} from '../src/machine-tools-form.js';
import { fileSays, movedTo } from '../src/machine-tools-moved.js';
import { faultSaid } from '../src/machine-tools-words.js';
import { DOCS, TRACKER, address, program, reviews, standing, variable, works } from './machine-tools-sample.js';

/** @typedef {import('../src/machine-tools-form.js').TypedTools} TypedTools */
/** @typedef {import('../src/machine-tools-form.js').ToolsForm} ToolsForm */
/** @typedef {(typed: TypedTools) => TypedTools} Step */

const USUAL = '/implementer';
const REVIEW = '/reviewer';
const QUICK = 'quick/implementer';

/** @param {ToolsForm} form @param {readonly Step[]} steps @returns {ToolsForm} */
const then = (form, ...steps) => ({ ...form, typed: steps.reduce((typed, step) => step(typed), form.typed) });

/** A form of what agents are given, with what was typed into it, step by step. @param {object} over @param {readonly Step[]} steps */
const typedInto = (over, ...steps) => then(formOf(standing(over)), ...steps);

/** Has a server say something else. @param {string} key @param {Parameters<typeof withServerWords>[2]} words @returns {Step} */
const says = (key, words) => (typed) => withServerWords(typed, key, words);

/** Gives an agent a server, or takes it away. @param {string} agent @param {string} server @param {boolean} [isGiven] @returns {Step} */
const gives = (agent, server, isGiven = true) => (typed) => withGiven(typed, agent, server, isGiven);

/** Adds a variable to an agent that has so many. @param {string} agent @param {number} had @param {{ name?: string, value?: string }} words @returns {Step} */
const adds = (agent, had, words) => (typed) => withVariableWords(withVariable(typed, agent), agent, `r${had + 1}`, words);

/** Adds a server as the third. @param {Parameters<typeof withServerWords>[2]} words @returns {Step} */
const addsServer = (words) => (typed) => withServerWords(withServer(typed), 'r3', words);

const TRACKER_ASKED = { was: 0, ...TRACKER };
const DOCS_ASKED = { was: 1, ...DOCS };
const usualAgent = { role: 'implementer' };
const quickAgent = { profile: 'quick', role: 'implementer' };

test('the arguments of a program are the lines of one field, and come back as they were', () => {
  for (const args of [[], ['a'], ['a', 'b c'], ['a', ''], [''], ['', 'a']]) {
    assert.deepEqual(argumentsIn(argumentsText(args)), args);
  }
  assert.deepEqual(argumentsIn('a\n'), ['a'], 'a new line at the end adds nothing');
});

test('only what is changed is asked for, a row by its place in the file, and an agent that is given a renamed or removed server with it', () => {
  const both = { agents: [works(null, [], ['tracker', 'docs']), reviews(null, []), works('quick', [], [])] };
  for (const [what, form, wanted] of /** @type {const} */ ([
    ['nothing is typed', typedInto({}), { servers: null, agents: [] }],
    ['a server is taken away and given back', typedInto({}, gives(USUAL, 'r1', false), gives(USUAL, 'r1')), { servers: null, agents: [] }],
    [
      'a variable and a server for one agent',
      typedInto({}, adds(QUICK, 0, { name: 'LOG_LEVEL', value: '' }), gives(QUICK, 'r2')),
      { servers: null, agents: [{ agent: quickAgent, environment: [{ was: null, name: 'LOG_LEVEL', value: '' }], servers: ['docs'] }] },
    ],
    [
      'a new server that nobody is given',
      typedInto({}, addsServer({ name: 'files', command: 'files-tools', arguments: '--root\n/srv' })),
      { servers: [TRACKER_ASKED, DOCS_ASKED, { was: null, ...program('files', 'files-tools', ['--root', '/srv']) }], agents: [] },
    ],
    [
      'a server is renamed',
      typedInto({}, says('r1', { name: 'issues' })),
      { servers: [{ ...TRACKER_ASKED, name: 'issues' }, DOCS_ASKED], agents: [{ agent: usualAgent, environment: null, servers: ['issues'] }] },
    ],
    [
      'two servers change their names with each other',
      typedInto(both, says('r1', { name: 'docs' }), says('r2', { name: 'tracker' })),
      { servers: [{ ...TRACKER_ASKED, name: 'docs' }, { ...DOCS_ASKED, name: 'tracker' }], agents: [{ agent: usualAgent, environment: null, servers: ['docs', 'tracker'] }] },
    ],
    [
      'a server is removed',
      typedInto({}, (typed) => withoutServer(typed, 'r1')),
      { servers: [DOCS_ASKED], agents: [{ agent: usualAgent, environment: null, servers: [] }] },
    ],
    [
      'a program becomes an address, and what was typed of the program stays behind',
      typedInto({}, says('r1', { kind: 'address', url: 'https://tools.example.com/mcp' })),
      { servers: [{ was: 0, ...address('tracker', 'https://tools.example.com/mcp') }, DOCS_ASKED], agents: [] },
    ],
    [
      'and is the program again',
      typedInto({}, says('r1', { kind: 'address', url: 'https://tools.example.com/mcp' }), says('r1', { kind: 'program' })),
      { servers: null, agents: [] },
    ],
    [
      'the headers of an address',
      typedInto({}, (typed) => withHeaderWords(withHeader(typed, 'r2'), 'r2', 'r2', { name: 'X-Team', variable: 'TEAM' }), (typed) => withoutHeader(typed, 'r2', 'r1')),
      { servers: [TRACKER_ASKED, { was: 1, ...address('docs', 'https://docs.example.com/mcp', { 'X-Team': 'TEAM' }) }], agents: [] },
    ],
    [
      'what the program of an agent does not take is taken from it',
      typedInto(
        { agents: [works('quick', [variable('LOG_LEVEL', 'debug')], ['tracker'], { takes_no_variables: 'Delta', takes_no_servers: 'Delta' })] },
        (typed) => withoutVariable(typed, QUICK, 'r1'),
        gives(QUICK, 'r1', false),
      ),
      { servers: null, agents: [{ agent: quickAgent, environment: [], servers: [] }] },
    ],
    [
      'the servers stand in the file alone, and one is taken from an agent',
      typedInto({ servers: 'in_file' }, gives(USUAL, 'tracker', false)),
      { servers: null, agents: [{ agent: usualAgent, environment: null, servers: [] }] },
    ],
  ])) {
    assert.deepEqual(wantedOf(form), wanted, what);
    assert.equal(asksNothing(form), wanted.servers === null && wanted.agents.length === 0, what);
  }
});

test('an agent can be given each server that has a name, but only keeps those it has where its program takes none or only the file lists them', () => {
  const takesNone = { takes_no_servers: 'Delta' };
  /** @param {ToolsForm} form @param {string} key */
  const ticks = (form, key) => ticksOf(form, key).map(({ name, isGiven }) => [name, isGiven]);
  assert.deepEqual(ticks(typedInto({}, addsServer({ name: '' })), USUAL), [['tracker', true], ['docs', false]]);
  assert.deepEqual(ticks(typedInto({}, says('r1', { name: 'issues' })), USUAL), [['issues', true], ['docs', false]]);
  assert.deepEqual(ticks(typedInto({ agents: [works(null, [], ['tracker'], takesNone)] }, gives(USUAL, 'r1', false)), USUAL), [['tracker', false]]);
  assert.deepEqual(ticks(typedInto({ agents: [works(null, [], [], takesNone)] }), USUAL), []);
  assert.deepEqual(ticks(typedInto({ servers: 'in_file' }), USUAL), [['tracker', true]]);
  assert.deepEqual(ticks(typedInto({}), REVIEW), []);
});

test('what is beyond the bounds of the form is said before it is sent, at the row of the request', () => {
  const lines = (/** @type {number} */ many) => 'x\n'.repeat(many);
  const servers = (/** @type {number} */ many) => ({ rows: Array.from({ length: many }, (_, at) => program(`s${at}`, './x')) });
  const variables = (/** @type {number} */ many, value = '') => Array.from({ length: many }, (_, at) => variable(`V_${at}`, value));
  const headers = (/** @type {number} */ many) => Object.fromEntries(Array.from({ length: many }, (_, at) => [`X-${at}`, 'KEY']));
  const program3 = (/** @type {Parameters<typeof withServerWords>[2]} */ words) => typedInto({}, addsServer({ name: 'files', command: './x', ...words }));
  const header = (/** @type {{ name?: string, variable?: string }} */ words) => typedInto({}, (typed) => withHeaderWords(withHeader(typed, 'r2'), 'r2', 'r2', { name: 'X-Team', variable: 'TEAM', ...words }));
  const one = (/** @type {{ name?: string, value?: string }} */ words) => typedInto({}, adds(USUAL, 1, { name: 'OTHER', ...words }));
  const address3 = (/** @type {string} */ url) => program3({ kind: 'address', url });
  const ofServer = (/** @type {string} */ field, /** @type {string} */ why, /** @type {number | null} */ item = null) => ['servers', 2, field, item, why];
  const ofHeader = (/** @type {string} */ field, /** @type {string} */ why) => ['servers', 1, field, 1, why];
  const ofVariable = (/** @type {string} */ field, /** @type {string} */ why) => ['agents', 0, field, 1, why];
  for (const [what, form, stop] of /** @type {[string, ToolsForm, unknown[] | null][]} */ ([
    ['a server of the longest name', program3({ name: 'n'.repeat(40) }), null],
    ['a longer one', program3({ name: 'n'.repeat(41) }), ofServer('name', 'long')],
    ['a name of nothing', program3({ name: ' ' }), ofServer('name', 'empty')],
    ['a name with a dot', program3({ name: 'a.b' }), ofServer('name', 'character')],
    ['a name that another server has', program3({ name: 'docs' }), ofServer('name', 'twice')],
    ['no program', program3({ command: '' }), ofServer('command', 'empty')],
    ['the longest program, counted in bytes', program3({ command: 'é'.repeat(500) }), null],
    ['a longer one', program3({ command: `${'é'.repeat(500)}x` }), ofServer('command', 'long')],
    ['a program in two lines', program3({ command: './x\n--y' }), ofServer('command', 'character')],
    ['an empty argument, and the most of them', program3({ arguments: `\n${lines(19)}` }), null],
    ['one argument too many', program3({ arguments: lines(21) }), ofServer('argument', 'many')],
    ['a tab in the second argument', program3({ arguments: 'a\nb\tc' }), ofServer('argument', 'character', 1)],
    ['a longer argument than there can be', program3({ arguments: 'x'.repeat(1001) }), ofServer('argument', 'long', 0)],
    ['no address', address3(''), ofServer('url', 'empty')],
    ['an address with a space', address3('https://x.example.com/a b'), ofServer('url', 'character')],
    ['a longer address than there can be', address3(`https://${'x'.repeat(1000)}`), ofServer('url', 'long')],
    ['a header without a name', header({ name: '' }), ofHeader('header', 'empty')],
    ['a header with a space in its name', header({ name: 'X Team' }), ofHeader('header', 'character')],
    ['a header that is there, in other letters', header({ name: 'authorization' }), ofHeader('header', 'twice')],
    ['a header without a variable', header({ variable: '' }), ofHeader('header_variable', 'empty')],
    ['a value in place of the variable', header({ variable: 'Bearer x' }), ofHeader('header_variable', 'character')],
    [
      'one header too many',
      typedInto({ servers: { rows: [address('docs', 'https://x.example.com', headers(10))] }, agents: [] }, (typed) => withHeaderWords(withHeader(typed, 'r1'), 'r1', 'r11', { name: 'X-Team', variable: 'TEAM' })),
      ['servers', 0, 'header', null, 'many'],
    ],
    ['the most servers', typedInto({ servers: servers(9), agents: [] }, (typed) => withServerWords(withServer(typed), 'r10', { name: 'files', command: './x' })), null],
    ['one too many', typedInto({ servers: servers(10), agents: [] }, (typed) => withServerWords(withServer(typed), 'r11', { name: 'files', command: './x' })), ['servers', null, null, null, 'many']],
    ['a variable without a name', one({ name: '' }), ofVariable('variable', 'empty')],
    ['a variable that begins with a digit', one({ name: '9A' }), ofVariable('variable', 'character')],
    ['a longer name of a variable than there can be', one({ name: 'A'.repeat(101) }), ofVariable('variable', 'long')],
    ['a variable that the agent has', one({ name: 'LOG_LEVEL' }), ofVariable('variable', 'twice')],
    ['the longest value', one({ value: 'x'.repeat(4000) }), null],
    ['a longer one', one({ value: 'x'.repeat(4001) }), ofVariable('value', 'long')],
    ['a value in two lines', one({ value: 'a\nb' }), ofVariable('value', 'character')],
    ['one variable too many', typedInto({ agents: [works(null, variables(30), [])] }, adds(USUAL, 30, { name: 'OTHER' })), ['agents', 0, 'variable', null, 'many']],
    [
      'more than one sealed text holds',
      typedInto({ agents: [works(null, variables(8, 'x'.repeat(4000)), []), reviews(null, variables(8, 'x'.repeat(4000)))] }, adds(USUAL, 8, { name: 'A' }), adds(REVIEW, 8, { name: 'A', value: 'x'.repeat(1600) })),
      ['form', null, null, null, 'large'],
    ],
  ])) {
    const said = stopOf(wantedOf(form));
    assert.deepEqual(said === null ? null : [said.place.part, said.place.row, said.place.field, said.place.item, said.why], stop, what);
  }
});

test('what is refused is found where it was typed, whichever agents were sent, and one that the page does not show is told apart', () => {
  const form = typedInto({}, adds(QUICK, 0, { name: 'LOG_LEVEL', value: 'x' }), gives(QUICK, 'r2'), (typed) => withoutServer(typed, 'r1'), adds(USUAL, 1, { name: 'OTHER' }), addsServer({ name: 'files' }));
  const only = typedInto({}, adds(QUICK, 0, { name: 'LOG_LEVEL', value: 'x' }), gives(QUICK, 'r2'));
  /** @param {ToolsForm} of @param {import('../src/machine-tools.js').Part} part @param {number | null} [row] @param {import('../src/machine-tools.js').Field | null} [field] @param {number | null} [item] */
  const at = (of, part, row = null, field = null, item = null) => placeOf(of, { part, row, field, item });
  for (const [place, spot, shown] of /** @type {const} */ ([
    [at(only, 'agents', 0, 'value', 0), 'agents.quick/implementer.variables.r1.value', true],
    [at(only, 'agents', 0, 'server', 0), 'agents.quick/implementer.servers.r2', true],
    [at(only, 'agents', 0), 'agents.quick/implementer', true],
    [at(only, 'agents', 0, 'variable'), 'agents.quick/implementer.variables', true],
    [at(only, 'agents', 7, 'value', 0), 'agents', true],
    [at(only, 'form'), 'form', false],
  ])) {
    assert.equal(place, spot);
    assert.equal(isShown(only, place), shown, spot);
  }
  assert.equal(at(form, 'agents', 0, 'was', 1), 'agents./implementer.variables.r2.name');
  for (const [place, spot] of /** @type {const} */ ([
    [at(form, 'servers', 0, 'url'), 'servers.r2.url'],
    [at(form, 'servers', 0, 'header'), 'servers.r2.headers'],
    [at(form, 'servers', 0, 'header_variable', 0), 'servers.r2.headers.r1.variable'],
    [at(form, 'servers', 0, 'was'), 'servers.r2.name'],
    [at(form, 'servers', 1, 'argument', 4), 'servers.r3.arguments'],
    [at(form, 'servers'), 'servers'],
  ])) {
    assert.equal(place, spot);
    assert.ok(isShown(form, place), spot);
  }
  assert.match(faultSaid({ part: 'servers', row: 1, field: 'argument', item: 2 }, 'expands'), /^Line 3: /);
});

test('a file that gets its first variable or server is told apart, as no older yw reads it', () => {
  const bare = { servers: { rows: [] }, agents: [works(null, [], []), reviews(null, [])] };
  assert.equal(isNewToOlder(typedInto(bare)), false);
  assert.equal(isNewToOlder(typedInto(bare, adds(USUAL, 0, { name: 'A' }))), true);
  assert.equal(isNewToOlder(typedInto(bare, (typed) => withServer(typed))), true);
  assert.equal(isNewToOlder(typedInto({ ...bare, servers: 'in_file' }, adds(USUAL, 0, { name: 'A' }))), false);
});

const LATER = 'b'.repeat(64);

/** A form once the file changed. @param {ToolsForm} form @param {object} over what the file says now */
const after = (form, over) => movedTo(form, standing({ digest: LATER, ...over }));

test('when the file changed meanwhile, what was typed goes on, and all else is what the file says now', () => {
  const FILES = program('files', './bin/files');
  const [usual, review, quick] = [works(null, [variable('LOG_LEVEL', 'debug')], ['tracker']), reviews(null, []), works('quick', [], [])];
  const agents = (/** @type {object[]} */ ...all) => ({ agents: all });
  const typed = typedInto({}, adds(USUAL, 1, { name: 'OTHER', value: 'x' }));
  const other = { was: null, name: 'OTHER', value: 'x' };
  const environment = (/** @type {object[]} */ ...rows) => ({ servers: null, agents: [{ agent: usualAgent, environment: rows, servers: null }] });
  for (const [what, form, now, wanted] of /** @type {const} */ ([
    ['a variable got another value', typed, agents(works(null, [variable('LOG_LEVEL', 'info')], ['tracker']), review, quick), environment({ was: 0, name: 'LOG_LEVEL', value: 'info' }, other)],
    ['a variable before it is new', typed, agents(works(null, [variable('A', '1'), variable('LOG_LEVEL', 'debug')], ['tracker']), review, quick), environment({ was: 0, name: 'A', value: '1' }, { was: 1, name: 'LOG_LEVEL', value: 'debug' }, other)],
    ['somebody added the same variable with another value', typed, agents(works(null, [variable('LOG_LEVEL', 'debug'), variable('OTHER', 'y')], ['tracker']), review, quick), environment({ was: 0, name: 'LOG_LEVEL', value: 'debug' }, { ...other, was: 1 })],
    ['somebody wrote the same', typed, agents(works(null, [variable('LOG_LEVEL', 'debug'), variable('OTHER', 'x')], ['tracker']), review, quick), { servers: null, agents: [] }],
    ['only the file changes the variables now', typed, agents({ ...usual, environment: 'in_file' }, review, quick), { servers: null, agents: [] }],
    [
      'a server is new in the file and somebody gave it to the agent, from whom another was taken here',
      typedInto({}, gives(USUAL, 'r1', false)),
      { servers: { rows: [FILES, TRACKER, DOCS] }, ...agents({ ...usual, servers: ['tracker', 'files'] }, review, quick) },
      { servers: null, agents: [{ agent: usualAgent, environment: null, servers: ['files'] }] },
    ],
    [
      'a server that was given here is another row now',
      typedInto({}, gives(QUICK, 'r2')),
      { servers: { rows: [DOCS, TRACKER] } },
      { servers: null, agents: [{ agent: quickAgent, environment: null, servers: ['docs'] }] },
    ],
    ['a server that was given here is gone', typedInto({}, gives(QUICK, 'r2')), { servers: { rows: [TRACKER] } }, { servers: null, agents: [] }],
    ['a server that was given here is gone, and another is new, which nobody gave', typedInto({}, gives(QUICK, 'r2')), { servers: { rows: [TRACKER, FILES] } }, { servers: null, agents: [] }],
    [
      'a server that was taken away here is gone, and the file gives the agent a new one, which stays',
      typedInto(agents({ ...usual, servers: ['docs'] }, review, quick), gives(USUAL, 'r2', false)),
      { servers: { rows: [TRACKER, FILES] }, ...agents({ ...usual, servers: ['files'] }, review, quick) },
      { servers: null, agents: [] },
    ],
    [
      'a renamed server says something else in the file, and what was typed of it stays',
      typedInto({}, says('r1', { name: 'issues' })),
      { servers: { rows: [program('tracker', './bin/other'), DOCS] } },
      { servers: [{ ...TRACKER_ASKED, name: 'issues' }, DOCS_ASKED], agents: [{ agent: usualAgent, environment: null, servers: ['issues'] }] },
    ],
    ['only the file changes the servers now', typedInto({}, gives(USUAL, 'r1', false)), { servers: 'in_file' }, { servers: null, agents: [{ agent: usualAgent, environment: null, servers: [] }] }],
    ['the form changes them again', typedInto({ servers: 'in_file' }, gives(USUAL, 'tracker', false)), {}, { servers: null, agents: [{ agent: usualAgent, environment: null, servers: [] }] }],
    ['the profile is gone', typedInto({}, adds(QUICK, 0, { name: 'A' })), agents(usual, review), { servers: null, agents: [] }],
    ['there is a new profile', typed, agents(usual, review, works('night', [variable('B', '2')], ['docs']), quick), environment({ was: 0, name: 'LOG_LEVEL', value: 'debug' }, other)],
  ])) {
    assert.deepEqual(wantedOf(after(form, now)), wanted, what);
  }
});

test('what the file says now is told where something else was typed, with the values, and so is a profile that is gone', () => {
  const [usual, review, quick] = [works(null, [variable('LOG_LEVEL', 'info')], ['tracker']), reviews(null, []), works('quick', [], [])];
  const typed = typedInto({}, adds(USUAL, 1, { name: 'OTHER', value: 'x' }), adds(QUICK, 0, { name: 'A' }), says('r2', { url: 'https://other.example.com/mcp' }), gives(USUAL, 'r2'));
  assert.deepEqual([...fileSays(typed)], [], 'nothing while the file is the one the person began with');
  assert.deepEqual([...fileSays(after(typed, { agents: [usual, review] }))], [
    ['servers', 'tracker: ./bin/tracker-tools --quiet\ndocs: https://docs.example.com/mcp, Authorization from DOCS_KEY'],
    ['agents', 'no profile quick. What you typed for it is gone.'],
    ['agents./implementer.variables', 'LOG_LEVEL: info'],
    ['agents./implementer.servers', 'tracker'],
  ]);
  const hidden = after(typed, { servers: 'in_file', agents: [{ ...usual, environment: 'in_file' }, review, quick] });
  assert.deepEqual([...fileSays(hidden).keys()], ['servers', 'agents./implementer.variables', 'agents.quick/implementer.variables']);
  assert.deepEqual([...fileSays(after(typedInto({}), { agents: [usual, review] }))], [], 'nothing was typed for the profile');
});
