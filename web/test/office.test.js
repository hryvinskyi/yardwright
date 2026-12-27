// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { TILE, planFor, wayTo } from '../src/office-plan.js';
import { openOffice } from '../src/office-walk.js';

/** @typedef {import('../src/office-walk.js').Guest} Guest */

const WIDE = planFor(1000);
const PLANS = [WIDE, planFor(360)];

/** @param {string} key @param {Partial<Guest>} [over] @returns {Guest} */
const guest = (key, over = {}) => ({ key, place: 'working', reviews: null, ...over });

/** @param {import('../src/office-walk.js').Office<Guest>} office @param {string} key */
function figureOf(office, key) {
  const figure = office.figures().find((one) => one.guest.key === key);
  assert.ok(figure !== undefined, `${key} is in the office`);
  return figure;
}

/** Lets a walk through the whole office end. @param {import('../src/office-walk.js').Office<Guest>} office */
const letWalk = (office) => {
  for (let step = 0; step < 400; step += 1) {
    office.move(33);
  }
};

test('from the door every spot is reached over free tiles, on both plans', () => {
  for (const plan of PLANS) {
    for (const spot of [...Object.values(plan.spots).flat(), plan.cup]) {
      const way = wayTo(plan, plan.door, spot);
      assert.deepEqual(way.at(-1), { x: spot.x, y: spot.y }, spot.id);
      for (const { x, y } of way.slice(0, -1)) {
        const tile = Math.floor((y - 1) / TILE) * plan.columns + Math.floor(x / TILE);
        assert.ok(!plan.closed.has(tile), `${spot.id}: ${x}, ${y}`);
      }
    }
  }
});

test('those who work when the page opens are at their places, and one who comes later walks in through the door', () => {
  const office = openOffice(WIDE);
  office.take([guest('early')]);
  assert.deepEqual(figureOf(office, 'early').way, []);
  office.take([guest('early'), guest('late')]);
  const { x, y, way } = figureOf(office, 'late');
  assert.deepEqual([x, y], [WIDE.door.x, WIDE.door.y]);
  assert.ok(way.length > 0);
});

test('one whose work moved on walks to the room for it and stays there', () => {
  const office = openOffice(WIDE);
  office.take([guest('a')]);
  office.take([guest('a', { place: 'checks' })]);
  assert.ok(figureOf(office, 'a').way.length > 0);
  letWalk(office);
  const { x, y, way, spot } = figureOf(office, 'a');
  assert.deepEqual([way, x, y], [[], spot.x, spot.y]);
  assert.ok(WIDE.spots.checks.includes(spot));
});

test('one with no work left goes out through the door', () => {
  const office = openOffice(WIDE);
  office.take([guest('a'), guest('b')]);
  office.take([guest('b')]);
  assert.equal(figureOf(office, 'a').spot, WIDE.door);
  letWalk(office);
  assert.deepEqual(office.figures().map((figure) => figure.guest.key), ['b']);
});

test('one who comes back on the way out turns round', () => {
  const office = openOffice(WIDE);
  office.take([guest('a')]);
  office.take([]);
  office.move(500);
  office.take([guest('a')]);
  letWalk(office);
  assert.ok(WIDE.spots.working.includes(figureOf(office, 'a').spot));
});

test('no two share a spot, and those a room has no spot for stay out of sight without moving the others', () => {
  const office = openOffice(WIDE);
  const all = Array.from({ length: 8 }, (_, n) => guest(`g${n}`));
  office.take(all.slice(2));
  const before = office.figures().map(({ guest: { key }, spot }) => [key, spot.id]);
  office.take(all);
  assert.deepEqual(office.figures().map(({ guest: { key }, spot }) => [key, spot.id]), before);
  assert.equal(new Set(before.map(([, spot]) => spot)).size, WIDE.spots.working.length);
});

test('a reviewer stands by the one whose work it reviews, and is in sight only with them', () => {
  const office = openOffice(WIDE);
  const [a, b, c] = ['a', 'b', 'c'].map((key) => guest(key, { place: 'review' }));
  assert.ok(a !== undefined && b !== undefined && c !== undefined);
  const readerOf = (/** @type {string} */ key) => guest(`${key} reviewer`, { place: 'review', reviews: key });
  office.take([a, b, readerOf('b'), c, readerOf('c')]);
  assert.equal(figureOf(office, 'b reviewer').spot.reviews, figureOf(office, 'b').spot.id);
  assert.deepEqual(office.figures().map((figure) => figure.guest.key).sort(), ['a', 'b', 'b reviewer']);
  office.take([b, readerOf('b'), c, readerOf('c')]);
  letWalk(office);
  assert.equal(figureOf(office, 'b reviewer').spot.reviews, figureOf(office, 'b').spot.id);
  assert.equal(figureOf(office, 'c reviewer').spot.reviews, figureOf(office, 'c').spot.id);
});

test('one at rest goes for a coffee and comes back to the same spot, which nobody took meanwhile', () => {
  const office = openOffice(WIDE);
  const resting = ['a', 'b'].map((key) => guest(key, { place: 'resting' }));
  office.take(resting);
  const { spot } = figureOf(office, 'a');
  let went = false;
  for (let step = 0; step < 4000; step += 1) {
    office.move(33);
    const away = office.figures().filter((figure) => figure.spot === WIDE.cup);
    assert.ok(away.length <= 1, 'one coffee at a time');
    if (!went && away.some((figure) => figure.guest.key === 'a')) {
      went = true;
      office.take([...resting, guest('c', { place: 'resting' })]);
      assert.notEqual(figureOf(office, 'c').spot, spot);
    }
    if (went && figureOf(office, 'a').seat === null) {
      break;
    }
  }
  assert.ok(went);
  assert.equal(figureOf(office, 'a').spot, spot);
});

test('an office that stands still has everybody where they go, and those who leave are gone', () => {
  const office = openOffice(WIDE);
  office.take([guest('a'), guest('b')]);
  office.take([guest('a', { place: 'review' })]);
  office.settle();
  const { x, y, way, spot } = figureOf(office, 'a');
  assert.deepEqual([way, x, y], [[], spot.x, spot.y]);
  assert.equal(office.figures().length, 1);
});
