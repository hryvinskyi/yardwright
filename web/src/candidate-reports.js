// @ts-check
/**
 * The reports of the candidates of each place: what is known of them, and when one is read again. Two places may keep
 * the same candidate, each with a report of its own.
 */

import { refusedWords } from './candidate-words.js';
import { tr } from './translate.js';

/** @typedef {import('./candidate-answers.js').Here} Here */
/** @typedef {import('./candidate-report.js').CandidateReport} CandidateReport */
/** @typedef {import('./kanban-control.js').Machine} Machine */

/** What is known of a report: that it is asked for, was told, or why it was not; what was told before stays. @typedef {{ standing: 'asking' | 'told' | 'failed', report: CandidateReport | null, why: string | null }} ReportSeat */

/** The reports by the place, and there by the candidate. @typedef {ReadonlyMap<string, ReadonlyMap<string, ReportSeat>>} Reports */

/** How a candidate stands, for telling whether its report holds still. A check at work changes more than its report is read for. @param {Here} here @param {string} candidate */
function signOf({ kept }, candidate) {
  const one = kept.find((other) => other.candidate === candidate);
  if (one === undefined || one.kind === 'unreadable') {
    return null;
  }
  return one.standing === 'checking' ? one.standing : `${one.standing} ${one.trials} ${one.beganAt.getTime()}`;
}

/**
 * @param {object} deps
 * @param {(machine: Machine, want: Record<string, unknown>) => Promise<Exclude<import('./machine-ask.js').Heard<import('./candidate-answers.js').CandidateAnswer>, { kind: 'given-up' | 'signed-out' }> | null>} deps.ask
 *   asks a checkout; `null` when nobody waits for the answer any more
 * @param {(place: string) => Machine | undefined} deps.askedAt the checkout that is asked about a place
 * @param {(place: string) => Here | null} deps.hereAt what the place told last
 * @param {() => boolean} deps.rests whether nothing is asked now
 * @param {() => void} deps.onChange
 */
export function candidateReports({ ask, askedAt, hereAt, rests, onChange }) {
  /** @type {Map<string, Map<string, ReportSeat>>} */
  const seats = new Map();
  /** How a candidate stood when its report was asked for, by the place and the candidate. @type {Map<string, string | null>} */
  const signs = new Map();

  const keyOf = (/** @type {string} */ place, /** @type {string} */ candidate) => `${place} ${candidate}`;
  const seatOf = (/** @type {string} */ place, /** @type {string} */ candidate) => seats.get(place)?.get(candidate);

  /** @param {string} place @param {string} candidate @param {ReportSeat | undefined} seat */
  const put = (place, candidate, seat) => {
    const there = new Map(seats.get(place));
    if (seat === undefined) {
      there.delete(candidate);
    } else {
      there.set(candidate, seat);
    }
    seats.set(place, there);
    onChange();
  };

  return {
    /** @returns {Reports} */
    all: () => seats,

    /** Whether what is known of it was told of the candidate as it stands now. @param {string} place @param {string} candidate */
    holds(place, candidate) {
      const here = hereAt(place);
      return seatOf(place, candidate)?.standing === 'told' && here !== null && signs.get(keyOf(place, candidate)) === signOf(here, candidate);
    },

    /** Whether the candidate stands otherwise than when its report was asked for. @param {string} place @param {string} candidate @param {Here} here */
    isOutdated: (place, candidate, here) => signs.get(keyOf(place, candidate)) !== signOf(here, candidate),

    /** Reads the report of a candidate. @param {string} place @param {string} candidate */
    async read(place, candidate) {
      const machine = askedAt(place);
      const before = seatOf(place, candidate);
      const report = before?.report ?? null;
      if (rests() || before?.standing === 'asking') {
        return;
      }
      if (machine === undefined) {
        put(place, candidate, { standing: 'failed', report, why: tr('No checkout listens there now.') });
        return;
      }
      const here = hereAt(place);
      signs.set(keyOf(place, candidate), here === null ? null : signOf(here, candidate));
      put(place, candidate, { standing: 'asking', report, why: null });
      const heard = await ask(machine, { do: 'report', candidate });
      if (heard === null) {
        // The page was hidden meanwhile: the report is asked for once it is seen again.
        signs.delete(keyOf(place, candidate));
        put(place, candidate, before);
      } else if (heard.kind === 'answered' && heard.answer.kind === 'report') {
        put(place, candidate, { standing: 'told', report: heard.answer.report, why: null });
      } else {
        const why = heard.kind === 'answered' && heard.answer.kind === 'refused'
          ? refusedWords(heard.answer.why, machine.host)
          : tr('{host} did not answer.', { host: machine.host });
        put(place, candidate, { standing: 'failed', report, why });
      }
    },
  };
}
