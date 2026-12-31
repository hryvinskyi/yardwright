// @ts-check
/**
 * Having a machine listen no more. Before the person agrees they see what goes on there and what waits. Which
 * machines listen is asked once one has said that it ends: one that a service starts is there again.
 */

import { FIRST } from './agents-place.js';
import { SESSION_ENDED, refusalText } from './kanban-outcomes.js';
import { plain } from './kanban-references.js';
import { askMachine, pause } from './machine-ask.js';
import { unheardOf } from './machine-form-desk.js';
import { MOST } from './run-list.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-control.js').Machine} Machine */
/** @typedef {import('./kanban-control.js').Order} Order */

/** How long after a machine said that it ends, and after each look, it is looked whether it left, in milliseconds. */
const LEAVES_MS = 1000;

/**
 * How often that is looked for. One that left without a word counts as listening for 45 seconds more, so a machine
 * that a look still finds after that has come back.
 */
const LOOKS = 50;

/** How long after a look that read no list the next is made, in milliseconds. */
const UNREAD_MS = 5000;

/** What is asked of a run and only a machine that knows of other places to begin from does. @type {readonly Order['kind'][]} */
const NEED_BEGINS_FROM = ['publish', 'retarget', 'go_on_from'];

/**
 * Whether a checkout carries out what was asked of another one on its machine. A start waits for the one chosen.
 * @param {Machine} machine
 * @param {Order['kind']} kind
 */
const takesOver = ({ beginsFrom }, kind) => kind !== 'start' && (beginsFrom || !NEED_BEGINS_FROM.includes(kind));

/**
 * What a card is at: how many runs are at work on the machine, `null` while or where that is not known; whether
 * it is asked to end; why it said nothing to that; why a request was not withdrawn; and what the items of the
 * requests are called, as far as that is known.
 * @typedef {{ atWork: number | null, items: ReadonlyMap<number, { ticket: string, title: string }>, isAsked: boolean, unheard: import('./machine-form-desk.js').Unheard | null, kept: string | null }} Card
 */

/** A machine that was asked to end while its window was closed, and why it did not. @typedef {{ machine: Machine, why: import('./machine-form-desk.js').Unheard }} Missed */

/** @typedef {ReturnType<typeof endDesk>} EndDesk */

/**
 * @template H
 * @param {object} deps
 * @param {Pick<import('./kanban-gateway.js').KanbanGateway, 'send' | 'ending' | 'runs' | 'item'>} deps.gateway
 * @param {() => import('./kanban-control.js').Known} deps.known which machines listen, and what they are asked
 * @param {() => Promise<boolean>} deps.look reads that again, unless nobody can see the page, and says whether it did
 * @param {import('./coalesce.js').Timer<H>} deps.timer
 * @param {() => void} deps.onChange
 * @param {() => void} deps.onSignedOut
 */
export function endDesk({ gateway, known, look, timer, onChange, onSignedOut }) {
  /** What is open, by the checkout. @type {Map<string, { machine: Machine, card: Card, asking: AbortController }>} */
  const opened = new Map();
  /** The checkouts that were asked to end and said nothing yet. @type {Set<string>} */
  const asked = new Set();
  /** The machines that said they end. @type {Map<string, Machine>} */
  const ended = new Map();
  /** Those that did not, for whoever closed the window. @type {Map<string, Missed>} */
  const missed = new Map();
  /** Those of them that a list was without since. @type {Set<string>} */
  const gone = new Set();
  /** Ends every wait once the page is left. */
  const leaving = new AbortController();

  /** @param {string} listener @param {Partial<Card>} change */
  const set = (listener, change) => {
    const open = opened.get(listener);
    if (open !== undefined) {
      opened.set(listener, { ...open, card: { ...open.card, ...change } });
      onChange();
    }
  };

  /** A machine that was asked to end is still waited for. @param {string} listener */
  const close = (listener) => {
    opened.get(listener)?.asking.abort();
    opened.delete(listener);
    onChange();
  };

  /** How many runs a process carries on a machine; `null` when that cannot be told. @param {Machine} machine @param {AbortSignal} signal */
  const countAtWork = async ({ id, resting }, signal) => {
    const read = await gateway.runs({ place: { ...FIRST, view: 'runs', machine: id, show: 'works' }, limit: MOST }, signal);
    return read.kind === 'ok' ? read.value.runs.filter(({ run }) => !resting.includes(run)).length : null;
  };

  /** The other checkouts of the same machine that listen. @param {Machine} machine */
  const beside = ({ id, listener }) => known().machines.filter((other) => other.id === id && other.listener !== listener);

  /** What waits for this checkout, and for no other that would take it over. @param {Machine} machine */
  const waiting = (machine) => {
    const others = beside(machine);
    return known().orders.filter(({ listener, standing, kind }) => listener === machine.listener && standing === 'waiting' && !others.some((other) => takesOver(other, kind)));
  };

  /** What the items of the requests that wait are called. @param {Machine} machine @param {AbortSignal} signal */
  const nameItems = async (machine, signal) => {
    const ids = [...new Set(waiting(machine).map(({ item }) => item))];
    const read = await Promise.all(ids.map((id) => gateway.item(id, signal)));
    return new Map(read.flatMap((one) => (one.kind === 'ok'
      ? [/** @type {const} */ ([one.value.id, { ticket: one.value.ticket.label, title: plain(one.value.title) }])]
      : [])));
  };

  /** Whether a checkout listens, as far as is known. @param {string} listener */
  const isThere = (listener) => known().machines.some((machine) => machine.listener === listener);

  /** Opens the window of a machine, unless it is open. @param {Machine} machine */
  const open = async (machine) => {
    const { listener } = machine;
    if (opened.has(listener)) {
      return;
    }
    const asking = new AbortController();
    const unheard = missed.get(listener)?.why ?? null;
    ended.delete(listener);
    forget(listener);
    opened.set(listener, { machine, card: { atWork: null, items: new Map(), isAsked: asked.has(listener), unheard, kept: null }, asking });
    onChange();
    const [atWork, items] = await Promise.all([countAtWork(machine, asking.signal), nameItems(machine, asking.signal)]);
    if (!asking.signal.aborted) {
      set(listener, { atWork, items });
    }
  };

  /** Forgets what was said of a machine whose window is closed. @param {string} listener */
  const forget = (listener) => {
    missed.delete(listener);
    gone.delete(listener);
  };

  /**
   * That nobody listens on a machine is over once it listens again. A list from before that was said can still
   * name it, so one that does counts only after one without the machine.
   */
  const takeBack = () => {
    if (known().status !== 'shown') {
      return;
    }
    for (const { machine: { listener }, why } of missed.values()) {
      if (!isThere(listener)) {
        gone.add(listener);
      } else if (why === 'nobody' && gone.has(listener)) {
        forget(listener);
      }
    }
  };

  /** Reads the list again, and says whether it is known now. */
  const isRead = async () => await look() && known().status === 'shown';

  /**
   * Looks whether a machine on which nobody listened is there, until a list was read that is newer than that.
   * @param {Missed} one
   */
  const lookAfter = async (one) => {
    const { listener } = one.machine;
    const stands = () => one.why === 'nobody' && missed.get(listener) === one && !leaving.signal.aborted;
    let isNew = await isRead();
    while (!isNew && stands()) {
      await pause(timer, UNREAD_MS, leaving.signal);
      isNew = await isRead();
    }
    if (!stands()) {
      return;
    }
    if (isThere(listener)) {
      forget(listener);
    } else {
      gone.add(listener);
    }
  };

  /** Waits until a machine that said it ends has left. @param {string} listener @param {AbortSignal} signal */
  const left = async (listener, signal) => {
    for (let looks = 0; looks < LOOKS && !signal.aborted && (looks === 0 || isThere(listener)); looks += 1) {
      await pause(timer, LEAVES_MS, signal);
      if (!signal.aborted) {
        await look();
      }
    }
  };

  return {
    /** What is open, in the order it was opened. @returns {readonly { machine: Machine, card: Card }[]} */
    opened: () => [...opened.values()],

    /** The machines that said they end, each with whether it listens again; `null` while that is not known. */
    ended: () => [...ended.values()].map((machine) => ({ machine, isBack: known().status === 'shown' ? isThere(machine.listener) : null })),

    /**
     * The machines that did not end, and whose window was closed by then. That nobody listens there is said for
     * as long as it is so.
     * @returns {readonly Missed[]}
     */
    missed: () => [...missed.values()].filter(({ machine, why }) => why !== 'nobody' || known().status !== 'shown' || !isThere(machine.listener)),

    /** Something new is known of which machines listen. */
    heard: takeBack,

    /** Takes away what was said of a machine whose window is closed. @param {string} listener */
    unsay(listener) {
      ended.delete(listener);
      forget(listener);
    },

    waiting,

    beside,

    open,

    /** Has a machine listen no more. @param {string} listener */
    async agree(listener) {
      const machine = opened.get(listener)?.machine;
      if (machine === undefined || asked.has(listener)) {
        return;
      }
      const { signal } = leaving;
      asked.add(listener);
      set(listener, { isAsked: true, unheard: null });
      const heard = await askMachine({
        make: () => gateway.send({ method: 'POST', path: `/run-listeners/${listener}/asks`, body: { want: 'end' } }),
        read: (ask) => gateway.ending(listener, ask, signal),
        timer,
        leaves: () => false,
      }, signal);
      if (heard.kind === 'answered') {
        await left(listener, signal);
      }
      asked.delete(listener);
      if (signal.aborted || heard.kind === 'given-up') {
        return;
      }
      if (heard.kind === 'answered') {
        ended.set(listener, machine);
        close(listener);
        return;
      }
      const one = { machine, why: unheardOf(heard) };
      if (opened.has(listener)) {
        set(listener, { isAsked: false, unheard: one.why });
      } else {
        missed.set(listener, one);
        onChange();
      }
      if (heard.kind === 'signed-out') {
        onSignedOut();
      } else {
        await lookAfter(one);
      }
    },

    /** Takes back a request that waits for a machine. @param {string} listener @param {Order} order */
    async withdraw(listener, { id }) {
      set(listener, { kept: null });
      const outcome = await gateway.send({ method: 'DELETE', path: `/run-orders/${id}` });
      if (outcome.kind === 'signed-out') {
        onSignedOut();
        set(listener, { kept: SESSION_ENDED });
        return;
      }
      await look();
      if (outcome.kind !== 'ok') {
        set(listener, { kept: outcome.kind === 'refused' ? refusalText(outcome) : tr('No answer came. If the request still stands here, withdraw it again.') });
      }
    },

    close,

    /** Asks nothing more. */
    stop() {
      leaving.abort();
      for (const { asking } of opened.values()) {
        asking.abort();
      }
      opened.clear();
    },
  };
}
