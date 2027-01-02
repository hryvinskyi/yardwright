// @ts-check
/**
 * What the page asks of the machines that keep candidates, and when. Which checkouts listen is read as the page
 * begins, when it is seen again, and after one of them did not answer. Every checkout is asked once what it has;
 * those that share their records are one place from then on, and one of them is asked for it. A place is looked at
 * again only while something can come of it, and never while nobody can see the page.
 */

import { placesOf } from './candidate-places.js';
import { proposalsOf } from './candidate-rows.js';
import { refusedWords } from './candidate-words.js';
import { refusalText } from './kanban-outcomes.js';
import { askMachine } from './machine-ask.js';
import { tr } from './translate.js';

/** @typedef {import('./candidate-answers.js').CandidateAnswer} CandidateAnswer */
/** @typedef {import('./candidate-answers.js').Here} Here */
/** @typedef {import('./candidate-places.js').Place} Place */
/** @typedef {import('./candidate-report.js').CandidateReport} CandidateReport */
/** @typedef {import('./candidate-rows.js').Ask} Ask */
/** @typedef {import('./candidate-rows.js').Want} Want */
/** @typedef {import('./candidate-rows.js').Wanted} Wanted */
/** @typedef {import('./kanban-control.js').Machine} Machine */
/** @typedef {import('./machine-ask.js').Heard<CandidateAnswer>} Heard */

/** How long after the answer to a look the next one is made, in milliseconds. */
const AGAIN_MS = 5000;

/** The refusals after which no machine of the project can be asked for anything. */
const ENDS_ALL = Object.freeze(['project_moved', 'project_ends']);

/**
 * What is known of a place: it is asked for the first time or anew; it told; it did not answer; or it cannot tell,
 * and why. What it told before stays.
 * @typedef {{ standing: 'asking' | 'told' | 'silent' | 'refused', here: Here | null, why: string | null }} Seat
 */

/** What is known of a report: that it is asked for, was told, or why it was not; what was told before stays. @typedef {{ standing: 'asking' | 'told' | 'failed', report: CandidateReport | null, why: string | null }} ReportSeat */

/**
 * @typedef {object} DeskState
 * @property {'reading' | 'shown' | 'failed'} control whether it is known which machines listen
 * @property {readonly (Place & Seat)[]} places
 * @property {readonly Machine[]} tooOld those that cannot be asked, as their yw is too old
 * @property {readonly (Ask & { place: string })[]} asks
 * @property {ReadonlyMap<string, ReportSeat>} reports by the candidate
 * @property {{ place: string, candidate: string } | null} opened the row whose report is open
 * @property {ReadonlyMap<string, import('./candidate-rows.js').ProposalStands>} proposals
 * @property {string | null} closed why no machine is asked any more
 */

/** @type {Seat} */
const UNKNOWN = Object.freeze({ standing: 'asking', here: null, why: null });

/** How a candidate stands, for telling whether its report holds still. A check at work changes more than its report is read for. @param {Here} here @param {string} candidate */
function signOf({ kept }, candidate) {
  const one = kept.find((other) => other.candidate === candidate);
  if (one === undefined || one.kind === 'unreadable') {
    return null;
  }
  return one.standing === 'checking' ? one.standing : `${one.standing} ${one.trials} ${one.beganAt.getTime()}`;
}

/** Why the server passed nothing on. @param {Extract<Heard, { kind: 'refused' }>} refusal */
const unpassed = (refusal) => (refusal.code === 'nobody_listens' ? tr('No checkout listens there now.') : refusalText(refusal));

/** Whether two things are the same wish, under whatever key. @param {Wanted} one @param {Want} other */
const isSameWish = (one, other) => one.do === other.do && JSON.stringify('how' in one ? one.how : null) === JSON.stringify('how' in other ? other.how : null);

/** @param {Want} want @param {string} candidate @param {() => string} newKey @returns {Wanted} */
const wantedOf = (want, candidate, newKey) => (want.do === 'stop' ? want : { ...want, key: newKey(), candidate });

/** @param {Here} here @param {string} key */
const isRunning = ({ processes }, key) => processes.some((process) => process.key === key && process.state.kind === 'runs');

/**
 * @template H
 * @param {object} deps
 * @param {() => Promise<import('./kanban-gateway.js').ReadOutcome<import('./kanban-control.js').Control>>} deps.control which machines listen
 * @param {import('./kanban-gateway.js').KanbanGateway['send']} deps.send
 * @param {import('./kanban-gateway.js').KanbanGateway['candidates']} deps.read the answer to an ask
 * @param {() => string} deps.newKey
 * @param {import('./coalesce.js').Timer<H>} deps.timer
 * @param {() => boolean} deps.hidden whether nobody can see the page
 * @param {() => void} deps.onChange
 * @param {() => void} deps.onSignedOut
 * @param {{ isReadOnly?: boolean }} [project] `isReadOnly`: whether the project takes no changes, so that no machine can be asked
 */
export function candidateDesk({ control, send, read, newKey, timer, hidden, onChange, onSignedOut }, { isReadOnly = false } = {}) {
  const stopped = new AbortController();
  const { signal } = stopped;
  /** @type {DeskState['control']} */
  let known = 'reading';
  /** @type {readonly Machine[]} */
  let machines = [];
  /** The checkouts that told and listen no more, of places that nobody else tells of. @type {readonly Machine[]} */
  let left = [];
  /** The folder that a checkout said it has. @type {Map<string, string>} */
  const folders = new Map();
  /** @type {Map<string, Seat>} */
  const seats = new Map();
  /** The places that are being asked, each with whether it is to be asked once more right after. @type {Map<string, { isWanted: boolean }>} */
  const looking = new Map();
  /** When a place is looked at next. @type {Map<string, { handle: H }>} */
  const next = new Map();
  /** @type {readonly (Ask & { place: string })[]} */
  let asks = [];
  /** @type {Map<string, ReportSeat>} */
  const reports = new Map();
  /** How a candidate stood when its report was asked for. @type {Map<string, string | null>} */
  const signs = new Map();
  /** @type {DeskState['opened']} */
  let opened = null;
  /** @type {DeskState['proposals']} */
  let proposals = new Map();
  /** @type {string | null} */
  let closed = null;
  /** @type {Promise<void> | null} */
  let reading = null;

  const isOver = () => signal.aborted || closed !== null;
  const places = () => placesOf([...machines.filter(({ keepsCandidates }) => keepsCandidates), ...left], (listener) => folders.get(listener) ?? null);
  const seatOf = (/** @type {string} */ id) => seats.get(id) ?? UNKNOWN;
  /** The checkout that is asked about a place; none while none of them listens. @param {string} id */
  const askedAt = (id) => places().find((place) => place.id === id)?.checkouts.find(({ listener }) => machines.some((one) => one.listener === listener));
  const hostOf = (/** @type {string} */ id) => places().find((place) => place.id === id)?.host ?? '';

  /** @param {string} id @param {Partial<Seat>} change */
  const seat = (id, change) => {
    seats.set(id, { ...seatOf(id), ...change });
    onChange();
  };

  /** @param {string} id @param {Partial<Ask>} change */
  const setAsk = (id, change) => {
    asks = asks.map((ask) => (ask.id === id ? { ...ask, ...change } : ask));
    onChange();
  };

  const unwait = (/** @type {string} */ id) => {
    const waits = next.get(id);
    if (waits !== undefined) {
      timer.clear(waits.handle);
      next.delete(id);
    }
  };

  /** @param {string} why */
  const close = (why) => {
    closed = why;
    [...next.keys()].forEach(unwait);
    onChange();
  };

  /** Lets what began by itself say why it failed: nobody waits for it. @param {Promise<void>} work */
  const unattended = (work) => {
    work.catch((error) => {
      if (!signal.aborted) {
        console.error('yw: a machine could not be asked about its candidates', error);
      }
    });
  };

  /**
   * Asks a checkout. What says the same of every machine is dealt with here, and is no answer then.
   * @param {Machine} machine @param {Record<string, unknown>} candidates @param {() => boolean} leaves
   * @returns {Promise<Exclude<Heard, { kind: 'given-up' | 'signed-out' }> | null>}
   */
  const ask = async ({ listener }, candidates, leaves) => {
    const heard = await askMachine({
      make: () => send({ method: 'POST', path: `/run-listeners/${listener}/asks`, body: { want: 'candidates', candidates } }),
      read: (number) => read(listener, number, signal),
      timer,
      leaves,
    }, signal);
    if (isOver() || heard.kind === 'given-up') {
      return null;
    }
    if (heard.kind === 'signed-out') {
      stop();
      onSignedOut();
      return null;
    }
    if (heard.kind === 'refused' && ENDS_ALL.includes(heard.code)) {
      close(refusalText(heard));
      return null;
    }
    return heard;
  };

  const readOnce = async () => {
    const answer = await control();
    if (isOver()) {
      return;
    }
    if (answer.kind === 'signed-out') {
      stop();
      onSignedOut();
      return;
    }
    if (answer.kind !== 'ok') {
      known = known === 'shown' ? 'shown' : 'failed';
      onChange();
      return;
    }
    const before = [...machines, ...left];
    known = 'shown';
    ({ machines } = answer.value);
    const isHeld = (/** @type {Machine} */ { id, listener }) => machines.some((one) => one.listener === listener || (one.id === id && folders.get(one.listener) === folders.get(listener)));
    left = before.filter((one, at) => folders.has(one.listener) && !isHeld(one) && before.findIndex(({ listener }) => listener === one.listener) === at);
    for (const { id, checkouts } of places()) {
      if (checkouts.every((one) => left.includes(one))) {
        seats.set(id, { ...seatOf(id), standing: 'silent' });
      }
    }
    if (isReadOnly && machines.length > 0) {
      close(tr('Your machines cannot be asked about their candidates: this project can only be read now.'));
      return;
    }
    onChange();
  };

  /** Reads which machines listen; whoever asks while it is read waits for the same answer. */
  const readControl = () => {
    reading ??= readOnce().finally(() => {
      reading = null;
    });
    return reading;
  };

  /** Whether something can come of a place without the person. @param {string} id */
  const goesOn = (id) => {
    const { here } = seatOf(id);
    return opened?.place === id
      || here?.isBusyInTerminal === true
      || here?.processes.some(({ state }) => state.kind === 'runs') === true
      || asks.some(({ place, standing, isSettled }) => place === id && !isSettled && standing !== 'refused');
  };

  /** Has a place looked at in a while, where something can come of it. @param {string} id */
  const later = (id) => {
    if (!isOver() && !next.has(id) && !looking.has(id) && seatOf(id).standing === 'told' && goesOn(id)) {
      next.set(id, {
        handle: timer.set(() => {
          next.delete(id);
          unattended(look(id));
        }, AGAIN_MS),
      });
    }
  };

  /**
   * Settles what was asked for by what is there now.
   * @param {string} id @param {Here} here @param {ReadonlySet<string>} begun the asks that the machine had begun before it was looked at
   */
  const settle = (id, here, begun) => {
    asks = asks.map((one) => {
      if (one.place !== id || one.isSettled || one.standing === 'refused' || one.standing === 'sending') {
        return one;
      }
      const isThere = one.want.do === 'stop'
        ? !isRunning(here, one.want.key)
        : begun.has(one.id) || here.processes.some(({ key }) => key === one.want.key);
      return isThere ? { ...one, standing: 'began', isSettled: true } : one;
    });
  };

  /** Reads the report of a candidate. @param {string} id @param {string} candidate */
  const readReport = async (id, candidate) => {
    const machine = askedAt(id);
    const before = reports.get(candidate);
    if (isOver() || hidden() || before?.standing === 'asking') {
      return;
    }
    if (machine === undefined) {
      reports.set(candidate, { standing: 'failed', report: before?.report ?? null, why: tr('No checkout listens there now.') });
      onChange();
      return;
    }
    const { here } = seatOf(id);
    signs.set(candidate, here === null ? null : signOf(here, candidate));
    reports.set(candidate, { standing: 'asking', report: before?.report ?? null, why: null });
    onChange();
    const heard = await ask(machine, { do: 'report', candidate }, hidden);
    const report = before?.report ?? null;
    if (heard === null) {
      // The page was hidden meanwhile: the report is asked for once it is seen again.
      signs.delete(candidate);
      if (before === undefined) {
        reports.delete(candidate);
      } else {
        reports.set(candidate, before);
      }
    } else if (heard.kind === 'answered' && heard.answer.kind === 'report') {
      reports.set(candidate, { standing: 'told', report: heard.answer.report, why: null });
    } else {
      const why = heard.kind === 'answered' && heard.answer.kind === 'refused'
        ? refusedWords(heard.answer.why, machine.host)
        : tr('{host} did not answer.', { host: machine.host });
      reports.set(candidate, { standing: 'failed', report, why });
    }
    onChange();
  };

  /** Reads the open report again, where its candidate stands otherwise than when it was read. @param {string} id @param {Here} here */
  const freshen = (id, here) => {
    if (opened?.place !== id) {
      return;
    }
    const { candidate } = opened;
    if (!here.kept.some((one) => one.candidate === candidate)) {
      opened = null;
    } else if (signs.get(candidate) !== signOf(here, candidate)) {
      unattended(readReport(id, candidate));
    }
  };

  /** What a checkout has, at the place that it says it has it at. @param {string} id @param {Machine} machine @param {Here} here @param {ReadonlySet<string>} begun @returns {string} the place */
  const take = (id, { id: on, listener }, here, begun) => {
    folders.set(listener, here.place);
    const there = `${on} ${here.place}`;
    if (there !== id) {
      seats.delete(id);
    }
    settle(there, here, begun);
    seat(there, { standing: 'told', here, why: null });
    freshen(there, here);
    return there;
  };

  /**
   * A checkout did not answer. Whether it still listens is read, and another one of the same place is asked when
   * it does not.
   * @param {string} id @param {Machine} machine
   */
  const missed = async (id, machine) => {
    seat(id, { standing: 'silent' });
    await readControl();
    const other = askedAt(id);
    if (other !== undefined && other.listener !== machine.listener && !isOver()) {
      await look(id);
    }
  };

  /** Asks a place what is there. While it is being asked, it is asked once more right after. @param {string} id @returns {Promise<void>} */
  const look = async (id) => {
    const under = looking.get(id);
    if (under !== undefined) {
      under.isWanted = true;
      return;
    }
    unwait(id);
    const machine = askedAt(id);
    if (isOver() || hidden() || machine === undefined) {
      return;
    }
    const now = { isWanted: false };
    looking.set(id, now);
    const begun = new Set(asks.filter(({ standing, want }) => standing === 'began' && want.do !== 'stop').map((one) => one.id));
    const heard = await ask(machine, { do: 'look' }, hidden);
    looking.delete(id);
    if (heard === null) {
      return;
    }
    let there = id;
    if (heard.kind === 'answered' && heard.answer.kind === 'here') {
      there = take(id, machine, heard.answer.here, begun);
    } else if (heard.kind === 'answered' && heard.answer.kind === 'refused') {
      seat(id, { standing: 'refused', why: refusedWords(heard.answer.why, machine.host) });
    } else {
      await missed(id, machine);
      return;
    }
    if (now.isWanted) {
      await look(there);
    } else {
      later(there);
    }
  };

  /** What came of something that was asked for. @param {Heard} heard @param {string} host @param {boolean} wasSent whether it may have been heard of before @returns {Partial<Ask>} */
  const cameOf = (heard, host, wasSent) => {
    if (heard.kind === 'refused') {
      return wasSent ? { standing: 'silent' } : { standing: 'refused', why: unpassed(heard) };
    }
    if (heard.kind !== 'answered') {
      return { standing: 'silent' };
    }
    const { answer } = heard;
    if (answer.kind === 'refused') {
      return { standing: 'refused', why: refusedWords(answer.why, host) };
    }
    return answer.kind === 'here' || answer.kind === 'report' ? { standing: 'silent' } : { standing: 'began', isSettled: answer.kind === 'over' };
  };

  /** Sends something that was asked for, and looks what became of it. @param {string} id */
  const deliver = async (id) => {
    const asked = asks.find((one) => one.id === id);
    if (asked === undefined || isOver()) {
      return;
    }
    const { place, want, standing: before } = asked;
    const wasSent = before === 'silent';
    const machine = askedAt(place);
    if (machine === undefined) {
      setAsk(id, wasSent ? {} : { standing: 'refused', why: tr('No checkout listens there now.') });
      return;
    }
    setAsk(id, { standing: 'sending' });
    const heard = await ask(machine, want, () => false);
    if (heard === null) {
      setAsk(id, { standing: 'silent' });
      return;
    }
    const became = cameOf(heard, machine.host, wasSent);
    setAsk(id, became);
    if (became.standing !== 'refused' || heard.kind === 'answered') {
      await look(place);
    }
  };

  /** Asks for the machines and then each place. */
  const lookAround = async () => {
    await readControl();
    if (!isOver()) {
      await Promise.all(places().map(({ id }) => look(id)));
    }
  };

  const stop = () => {
    stopped.abort();
    [...next.keys()].forEach(unwait);
  };

  return {
    /** @returns {DeskState} */
    state: () => ({
      control: known,
      places: places().map((place) => ({ ...place, ...seatOf(place.id) })),
      tooOld: machines.filter(({ keepsCandidates }) => !keepsCandidates),
      asks,
      reports,
      opened,
      proposals,
      closed,
    }),

    /** The page is seen, for the first time or again. */
    see() {
      if (!isOver() && !hidden()) {
        unattended(lookAround());
      }
    },

    /** Asks a place once more that did not answer; or which machines listen, where that is not known. @param {string} [id] */
    again(id) {
      if (id !== undefined) {
        seat(id, { standing: 'asking' });
      }
      unattended(readControl().then(() => (id === undefined ? lookAround() : look(id))).then(() => {
        if (id !== undefined && seats.get(id)?.standing === 'asking' && askedAt(id) === undefined) {
          seat(id, { standing: 'silent' });
        }
      }));
    },

    /** Opens the report of a candidate, and closes the one that was open. @param {string} id @param {string} candidate */
    open(id, candidate) {
      opened = { place: id, candidate };
      const { here } = seatOf(id);
      if (reports.get(candidate)?.standing !== 'told' || here === null || signs.get(candidate) !== signOf(here, candidate)) {
        unattended(readReport(id, candidate));
      }
      later(id);
      onChange();
    },

    close() {
      opened = null;
      onChange();
    },

    /**
     * Asks for something in a row. What was asked for there before, and may have been heard of, is sent again as it was.
     * @param {string} place @param {{ id: string, scenario: string | null }} row @param {Want} want
     */
    press(place, { id: of, scenario }, want) {
      const before = asks.find((one) => one.of === of && one.place === place && one.standing === 'silent' && !one.isSettled && isSameWish(one.want, want));
      if (before !== undefined) {
        unattended(deliver(before.id));
        return;
      }
      const wanted = wantedOf(want, of, newKey);
      const id = `${wanted.do} ${wanted.key}`;
      asks = [
        ...asks.filter((one) => one.id !== id && (one.of !== of || one.standing !== 'refused')),
        { id, place, want: wanted, of, scenario, standing: 'sending', why: null, isSettled: false },
      ];
      unattended(deliver(id));
      onChange();
    },

    /** Sends again what nobody knows to be heard of, under its key. @param {string} id */
    repeat(id) {
      unattended(deliver(id));
    },

    /** Takes away what was said of something under this key. @param {string} key */
    drop(key) {
      asks = asks.filter(({ want, standing }) => want.key !== key || standing === 'sending');
      onChange();
    },

    /** Which proposals the page shows now. @param {readonly { candidate: string, place: import('./candidate-rows.js').ProposalStands }[]} shown */
    proposalsAre(shown) {
      proposals = proposalsOf(shown);
      // The proposal that came of it stands on the page from now on.
      asks = asks.filter(({ want, isSettled }) => want.do !== 'propose' || !isSettled || (proposals.get(want.candidate) ?? 'closed') === 'closed');
      onChange();
    },

    /** Asks nothing more. */
    stop,
  };
}
