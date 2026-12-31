import assert from 'node:assert/strict';
import { test } from 'node:test';

import { filesIn, filesOfRun, placeOf, whoseFiles } from '../src/files-place.js';
import { MAC, RUN, machine } from './kanban-sample.js';

/** @typedef {import('../src/files-place.js').Whose} Whose */
/** @typedef {import('../src/kanban-control.js').Machine} Machine */

const STUDIO = { id: '00000000000000000000000000000a12', host: 'alice-studio' };

/** What the scripts of a page read of a field with these attributes. @param {ReturnType<typeof filesIn>} given */
const dataOf = (given) => ({ filesOf: given['data-files-of'], filesNear: given['data-files-near'] });

/** @type {[string, ReturnType<typeof filesIn>, Whose][]} */
const WRITTEN = [
  ['a run and its machine', filesOfRun(RUN, MAC.id), { kind: 'run', run: RUN, near: MAC.id }],
  ['a run whose machine is not known', filesOfRun(RUN, null), { kind: 'run', run: RUN, near: null }],
  ['some repositories, near a machine', filesIn(['api', 'web'], MAC.id), { kind: 'in', repositories: ['api', 'web'], near: MAC.id }],
  ['no repository', filesIn([], null), { kind: 'in', repositories: [], near: null }],
];

for (const [what, given, read] of WRITTEN) {
  test(`a field that names ${what} is read as it was written`, () => {
    assert.deepEqual(whoseFiles(dataOf(given)), read);
  });
}

test('a field that names no files, or names them in a way the page does not know, has none', () => {
  assert.equal(whoseFiles({}), null);
  assert.equal(whoseFiles({ filesOf: 'item:7' }), null);
});

/** A checkout that names its files, by the last letter of its key. @param {string} letter @param {Partial<Machine>} [over] */
const checkout = (letter, over = {}) => machine({ listener: letter.repeat(32), namesFiles: true, ...over });
/** One whose yw does not. @param {string} letter @param {Partial<Machine>} [over] */
const older = (letter, over = {}) => checkout(letter, { namesFiles: false, ...over });

/** @param {string} run @param {string | null} near @returns {Whose} */
const ofRun = (run, near) => ({ kind: 'run', run, near });
/** @param {readonly string[]} repositories @param {string | null} [near] @returns {Whose} */
const inside = (repositories, near = null) => ({ kind: 'in', repositories, near });

/** Whom a checkout is asked through. @param {string} letter @param {string} [host] @returns {ReturnType<typeof placeOf>} */
const asks = (letter, host = MAC.host) => ({ kind: 'there', asks: `/run-listeners/${letter.repeat(32)}/asks`, host });

/** @type {[string, Whose, readonly Machine[], ReturnType<typeof placeOf>][]} */
const PLACES = [
  ['a run is asked about by its key, on its own machine', ofRun('r/1', MAC.id), [checkout('a', STUDIO), checkout('b')],
    { kind: 'there', asks: '/runs/r%2F1/asks', host: MAC.host }],
  ['one checkout on the machine of a run that names files is enough', ofRun(RUN, MAC.id), [older('a'), checkout('b')],
    { kind: 'there', asks: `/runs/${RUN}/asks`, host: MAC.host }],
  ['a run has no files while only another machine listens', ofRun(RUN, MAC.id), [checkout('a', STUDIO)], { kind: 'none', why: { is: 'deaf' } }],
  ['a run whose machine is not known has none', ofRun(RUN, null), [checkout('a')], { kind: 'none', why: { is: 'deaf' } }],
  ['a run on a machine with nothing but an older yw has none', ofRun(RUN, MAC.id), [older('a')], { kind: 'none', why: { is: 'old', host: MAC.host } }],

  ['a named repository is asked for where somebody listens for it', inside(['web']), [checkout('a'), checkout('b', { repository: 'web' })], asks('b')],
  ['of several named ones the only one that is listened for is taken', inside(['api', 'web']), [checkout('b', { repository: 'web' })], asks('b')],
  ['several named ones that are listened for are too many', inside(['api', 'web']), [checkout('a'), checkout('b', { repository: 'web' })],
    { kind: 'none', why: { is: 'several' } }],
  ['with none named the only one that is listened for is taken', inside([]), [checkout('b', { repository: 'web' })], asks('b')],
  ['with none named several that are listened for are too many', inside([]), [checkout('a'), checkout('b', { repository: 'web' })],
    { kind: 'none', why: { is: 'unnamed' } }],
  ['a named repository nobody listens for has no files', inside(['web']), [checkout('a')], { kind: 'none', why: { is: 'unheard', repositories: ['web'] } }],
  ['where nothing listens there are none', inside(['web']), [], { kind: 'none', why: { is: 'deaf' } }],

  ['a checkout that names files goes before an older one on the machine of the run', inside(['api'], MAC.id), [older('a'), checkout('b', STUDIO)], asks('b', STUDIO.host)],
  ['of two that name them the one on the machine of the run is asked', inside(['api'], STUDIO.id), [checkout('a'), checkout('b', STUDIO)], asks('b', STUDIO.host)],
  ['without a run the first by the name of its machine is asked', inside(['api']), [checkout('a', STUDIO), checkout('b')], asks('b')],
  ['of two on one machine it is the same one in whatever order they come', inside(['api']), [checkout('b'), checkout('a')], asks('a')],
  ['where every checkout has an older yw there are none', inside(['api'], STUDIO.id), [older('a'), older('b', STUDIO)], { kind: 'none', why: { is: 'old', host: STUDIO.host } }],
];

for (const [rule, whose, machines, place] of PLACES) {
  test(rule, () => {
    assert.deepEqual(placeOf(whose, machines), place);
  });
}
