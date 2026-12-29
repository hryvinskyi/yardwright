// @ts-check
/**
 * The files that the machines of a person name while they write: what a machine answers, parsed, and the
 * desk that asks for it. One question waits at a time on a page, since a machine hears of one only every
 * other second and the server keeps few. What came is kept for each run and each checkout by itself, so
 * that it serves whoever comes back to the same place, and no name of a file goes anywhere else.
 */

import { placeOf } from './files-place.js';
import { lineOf } from './files-words.js';
import { askMachine } from './machine-ask.js';
import { filesFor, isEnough, toAsk } from './repository-files.js';
import { flag, list, nullable, record, text } from './shape.js';

/** @typedef {import('./files-place.js').Whose} Whose */
/** @typedef {import('./files-words.js').Standing} Standing */
/** @typedef {import('./repository-files.js').KnownFiles} KnownFiles */

/** What a machine named: some paths, and whether these are all that fit. @typedef {Pick<KnownFiles, 'names' | 'whole'>} Named */

/** @type {import('./shape.js').Parse<Named>} */
const named = (value, path) => {
  const { names, whole } = record(record(value, path).files, `${path}.files`);
  return { names: list(text)(names, `${path}.files.names`), whole: flag(whole, `${path}.files.whole`) };
};

/**
 * The files a machine named; `null` while it did not answer.
 * @param {unknown} body the parsed JSON
 * @returns {Named | null}
 * @throws {import('./shape.js').ContractError} when the answer is not of that shape
 */
export const parseNamed = (body) => nullable(named)(record(body, '$').answer, '$.answer');

/** How long the machines are taken for what was read, and how long nothing is asked again after a failure, in milliseconds. */
const AGAIN_MS = 10_000;

/** @typedef {import('./machine-ask.js').Heard<Named>} Heard */

/** Why there are no files, by what the server refuses the question with. @type {Readonly<Record<string, 'deaf' | 'old'>>} */
const REFUSED = Object.freeze({ nobody_listens: 'deaf', files_unsupported: 'old' });

/**
 * Why there are none after each other end; `null` where the line does not say it, since the page tells of
 * a session that ended in a place of its own.
 * @type {Readonly<Record<Exclude<Heard['kind'], 'refused'>, 'unlisted' | 'silent' | 'unreached' | null>>}
 */
const UNNAMED = Object.freeze({
  answered: 'unlisted', silent: 'silent', failed: 'unreached', 'signed-out': null, 'given-up': null,
});

/** @param {Heard} heard @param {string} host @returns {Standing | null} */
function whyNone(heard, host) {
  const is = heard.kind === 'refused' ? REFUSED[heard.code] ?? 'unreached' : UNNAMED[heard.kind];
  return is === null ? null : { is, host };
}

/**
 * What is offered to who calls a file.
 * @typedef {object} Offered
 * @property {readonly import('./repository-files.js').RepositoryFile[]} files
 * @property {string | null} line what is said of them; `null` when there is nothing to say
 * @property {boolean} waits whether a machine is being asked
 */

/** @param {Standing | null} standing @param {Offered['files']} [files] @returns {Offered} */
const offer = (standing, files = []) => ({
  files, line: standing === null ? null : lineOf(standing), waits: standing?.is === 'asking',
});

/** Why something came to nothing, and when. @typedef {{ why: Standing | null, at: number }} Failure */

/** What is known of the files of a place, and how the last question there failed, if it did. @typedef {{ known: KnownFiles | null, failed: Failure | null }} Kept */

/** @type {Readonly<Kept>} */
const UNASKED = Object.freeze({ known: null, failed: null });

/** @typedef {ReturnType<typeof machineFiles>} MachineFiles */

/**
 * @template H
 * @param {object} deps
 * @param {import('./kanban-gateway.js').KanbanGateway['control']} deps.control
 * @param {import('./kanban-gateway.js').KanbanGateway['send']} deps.send
 * @param {import('./kanban-gateway.js').KanbanGateway['files']} deps.files
 * @param {import('./coalesce.js').Timer<H>} deps.timer
 * @param {() => number} deps.now
 * @param {() => boolean} deps.hidden whether nobody can see the page
 * @param {() => void} deps.onChange tells that something else can be offered, or asked for, by now
 * @param {() => void} deps.onSignedOut
 */
export function machineFiles({ control, send, files, timer, now, hidden, onChange, onSignedOut }) {
  /** @type {readonly import('./kanban-control.js').Machine[] | null} */
  let machines = null;
  /** Why the machines are not known. @type {Standing | null} */
  let unread = null;
  let readAt = Number.NEGATIVE_INFINITY;
  let isReading = false;
  let isAsking = false;
  /** By the address of the questions. @type {Map<string, Kept>} */
  const places = new Map();
  // Nothing takes a question back: whoever comes back to its place is served by the answer.
  const { signal } = new AbortController();

  /** @param {string} asks @returns {Kept} */
  const keptOf = (asks) => places.get(asks) ?? UNASKED;

  /** @param {number} at */
  const isLongAgo = (at) => now() - at > AGAIN_MS;

  /** @param {Kept} kept */
  const mayAsk = ({ failed }) => failed === null || isLongAgo(failed.at);

  const readMachines = async () => {
    isReading = true;
    const outcome = await control(signal);
    isReading = false;
    readAt = now();
    if (outcome.kind === 'ok') {
      ({ machines } = outcome.value);
    } else if (outcome.kind === 'signed-out') {
      unread = null;
      onSignedOut();
    } else {
      unread = { is: 'unreached' };
    }
    onChange();
  };

  /**
   * What is kept of a place after a question; a machine where nothing fits says that this is all.
   * @param {Kept} before
   * @param {Heard} heard
   * @param {string} host
   * @param {string} sought
   * @returns {Kept}
   */
  const keptAfter = ({ known }, heard, host, sought) => (heard.kind === 'answered' && (heard.answer.names.length > 0 || heard.answer.whole)
    ? { known: { ...heard.answer, sought, at: now() }, failed: null }
    : { known, failed: { why: whyNone(heard, host), at: now() } });

  /**
   * @param {{ asks: string, host: string }} place
   * @param {string} sought
   */
  const ask = async ({ asks, host }, sought) => {
    isAsking = true;
    const heard = await askMachine({
      make: () => send({ method: 'POST', path: asks, body: { want: 'files', ...(sought === '' ? {} : { sought }) } }),
      read: (number) => files(asks, number, signal),
      timer,
      leaves: hidden,
    }, signal);
    isAsking = false;
    if (heard.kind !== 'given-up') {
      places.set(asks, keptAfter(keptOf(asks), heard, host, sought));
    }
    if (heard.kind === 'signed-out') {
      onSignedOut();
    }
    onChange();
  };

  return {
    /**
     * Asks for what `typed` lacks, when it is time to.
     * @param {Whose} whose
     * @param {string} typed
     * @param {boolean} isNew whether the person began to call something just now
     */
    seek(whose, typed, isNew) {
      if (hidden() || isReading) {
        return;
      }
      if ((isNew || machines === null) && isLongAgo(readAt)) {
        readMachines();
        return;
      }
      const place = machines === null ? null : placeOf(whose, machines);
      if (place?.kind !== 'there') {
        return;
      }
      const kept = keptOf(place.asks);
      const question = mayAsk(kept) ? toAsk(kept.known, typed, now(), isAsking) : null;
      if (question !== null) {
        ask(place, question.sought);
      }
    },

    /**
     * What there is for `typed` now.
     * @param {Whose} whose
     * @param {string} typed
     * @returns {Offered}
     */
    offered(whose, typed) {
      if (machines === null) {
        return offer(unread);
      }
      const place = placeOf(whose, machines);
      if (place.kind === 'none') {
        // Another machine may listen by now, so the reason is told once that is known.
        return offer(isReading ? null : place.why);
      }
      const { asks, host } = place;
      const kept = keptOf(asks);
      const { known, failed } = kept;
      const found = filesFor(known, typed);
      const isLacking = toAsk(known, typed, now(), false) !== null;
      if (isLacking && mayAsk(kept)) {
        return offer({ is: 'asking', host }, found);
      }
      if (isLacking && found.length === 0) {
        return offer(failed?.why ?? null);
      }
      if (known?.whole === false && !isEnough(typed)) {
        return offer({ is: 'some', host }, found);
      }
      return offer(found.length === 0 ? null : { is: 'there', host }, found);
    },
  };
}
