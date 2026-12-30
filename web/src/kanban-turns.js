// @ts-check
/**
 * The turns of a run, each the work of its agent up to a finished answer, and the times its person had it
 * go back, parsed; and which turn a place among them stands after. Pure.
 */

import { flag, id, instant, list, nullable, record, text } from './shape.js';

/** Where a run goes back to: to the end of a turn, or to where it was before a return. @typedef {{ kind: 'turn' | 'return', number: number }} Place */

/**
 * That a run is to go back, and whether its files are too. A place of a kind not known here is `null`.
 * @typedef {{ to: Place | null, files: boolean }} GoingBack
 */

/**
 * @typedef {object} Turn
 * @property {number} number
 * @property {number} session the number of the session it was in
 * @property {Date} at when it ended
 * @property {boolean} canBring whether the files can become again what they were then
 * @property {boolean} leftTalk whether the agent goes on without the talk of it
 * @property {boolean} leftWork whether the files hold its work no longer
 */

/**
 * One time that the person had the run go back.
 * @typedef {object} Return
 * @property {number} number
 * @property {Date} at
 * @property {Place} to
 * @property {boolean} canBring whether the files can become again what they were before it
 */

/** The last of both, by their numbers. @typedef {{ turns: readonly Turn[], returns: readonly Return[] }} Turns */

/**
 * What says that the files can come back. Any other answer, one not known here included, says that they
 * cannot: files that may not be had are not offered.
 */
const CAN = 'can';

/** A place; `null` for one of a kind not known here. @type {import('./shape.js').Parse<Place | null>} */
export const placeTold = (value, path) => {
  const raw = record(value, path);
  const turn = nullable(id)(raw.turn, `${path}.turn`);
  const before = nullable(id)(raw.return, `${path}.return`);
  if (turn !== null) {
    return { kind: 'turn', number: turn };
  }
  return before === null ? null : { kind: 'return', number: before };
};

/** The wish to go back. @type {import('./shape.js').Parse<GoingBack>} */
export const goingBack = (value, path) => ({ to: placeTold(value, path), files: flag(record(value, path).files, `${path}.files`) });

/** @type {import('./shape.js').Parse<Turn>} */
const turn = (value, path) => {
  const raw = record(value, path);
  return {
    number: id(raw.number, `${path}.number`),
    session: id(raw.session, `${path}.session`),
    at: instant(raw.at, `${path}.at`),
    canBring: text(raw.files, `${path}.files`) === CAN,
    leftTalk: raw.left_talk === true,
    leftWork: raw.left_work === true,
  };
};

/** One that led to a place not known here is passed over. @type {import('./shape.js').Parse<Return[]>} */
const goneBack = (value, path) => {
  const raw = record(value, path);
  const to = placeTold(raw.to, `${path}.to`);
  return to === null ? [] : [{
    number: id(raw.number, `${path}.number`),
    at: instant(raw.at, `${path}.at`),
    to,
    canBring: text(raw.files_before, `${path}.files_before`) === CAN,
  }];
};

/** The turns and the returns, out of what a machine tells of the sessions of a run. @type {import('./shape.js').Parse<Turns>} */
export const runTurns = (value, path) => {
  const raw = record(value, path);
  return {
    turns: nullable(list(turn))(raw.turns, `${path}.turns`) ?? [],
    returns: nullable(list(goneBack))(raw.returns, `${path}.returns`)?.flat() ?? [],
  };
};

/** @param {Place | null} one @param {Place | null} other */
export const isSamePlace = (one, other) => one?.kind === other?.kind && one?.number === other?.number;

/** A place as a form names it. @param {Place} place @returns {string} */
export const placeNamed = ({ kind, number }) => `${kind} ${number}`;

/** The place that `placeNamed` named; `null` for any other words. @param {string} name @returns {Place | null} */
export function placeIn(name) {
  const [kind, number = ''] = name.split(' ');
  return (kind === 'turn' || kind === 'return') && /^[1-9]\d*$/.test(number) ? { kind, number: Number(number) } : null;
}

/**
 * The turn that a place stands after. Where a run was before a return is after the turn that ended last by
 * then, or where the return before it led to when no turn ended in between. `null` when the run does not
 * tell of that turn, or of what came before the return.
 * @param {Turns} run
 * @param {Place} place
 * @returns {Turn | null}
 */
export function turnAt({ turns, returns }, { kind, number }) {
  if (kind === 'turn') {
    return turns.find((one) => one.number === number) ?? null;
  }
  const one = returns.find((back) => back.number === number);
  if (one === undefined) {
    return null;
  }
  const last = turns.filter((ended) => ended.at <= one.at).at(-1) ?? null;
  if (number === 1) {
    return last;
  }
  const before = returns.find((back) => back.number === number - 1);
  if (before === undefined) {
    return null;
  }
  return last !== null && last.at > before.at ? last : turnAt({ turns, returns }, before.to);
}
