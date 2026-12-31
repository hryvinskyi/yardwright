// @ts-check
/**
 * Where a person makes the pool of worktrees of a machine, or changes it, with the code of the machine. Its
 * worktrees are prepared there after that, and that can take long: while the form is open or was saved last,
 * the machine is asked on how far they are. That touches nothing of what is typed.
 */

import { asksNothing, fileSays, formOf, movedTo, stopOf, wantedOf } from './machine-pool-form.js';
import { followPreparing } from './machine-pool-preparing.js';
import { faultSaid } from './machine-pool-words.js';
import { parsePoolAnswer } from './machine-pool.js';
import { sealedDesk } from './machine-sealed-desk.js';

/** @typedef {import('./machine-pool.js').Refusal} Refusal */
/** @typedef {import('./machine-pool.js').Standing} Standing */

/** Why there is nothing to show. @typedef {import('./machine-sealed-desk.js').Locked | import('./machine-pool.js').NotShown} Closed */

/** Runs or holders of worktrees are in the way, or the file is a link or could not be written. @typedef {Extract<Refusal, { is: 'runs_at_work' | 'held' | 'linked' | 'not_written' }>} InTheWay */

/** @typedef {import('./machine-form-desk.js').Unsaved<Closed, InTheWay>} Unsaved */

/** @typedef {import('./machine-form-desk.js').Card<import('./machine-pool-form.js').PoolForm, Closed, InTheWay>} Card */

/** How far the worktrees are, and the folder in which the last change left those there were before. @typedef {import('./machine-pool-words.js').Progress & { leftIn: string | null }} Pool */

/** @type {import('./machine-sealed-desk.js').SealedRules<Standing, import('./machine-pool-form.js').Typed, Closed, Exclude<Refusal, { is: 'changed' }>, InTheWay>} */
const RULES = Object.freeze({
  formOf,
  wantedOf,
  asksNothing,
  stopOf: (form) => {
    const stop = stopOf(form);
    return stop === null ? null : { place: stop.place, why: faultSaid(stop.place, stop.fault) };
  },
  movedTo,
  hasRest: (form) => fileSays(form).size > 0,
  refused: (_form, refusal) => (refusal.is === 'field' ? { is: 'field', place: refusal.field, why: faultSaid(refusal.field, refusal.why) } : refusal),
});

/** @typedef {ReturnType<typeof poolDesk>} PoolDesk */

/**
 * @template H
 * @param {import('./machine-sealed-desk.js').SealedDeskDeps<H> & { hidden: () => boolean }} deps `hidden` says whether
 *   nobody can see the page
 */
export function poolDesk({ hidden, ...deps }) {
  const { timer, onChange, onSignedOut } = deps;
  /** What the machines told last of their pools, by the checkout. @type {Map<string, Pool>} */
  const pools = new Map();

  /** @param {string} listener @param {Standing} standing */
  const hear = (listener, { fields, worktrees, leftIn }) => {
    if (fields === null || worktrees === null) {
      pools.delete(listener);
    } else {
      pools.set(listener, { count: fields.count, ...worktrees, isTold: true, leftIn: leftIn ?? pools.get(listener)?.leftIn ?? null });
    }
  };

  const desk = sealedDesk({ ...deps, about: 'pool', parse: parsePoolAnswer, rules: RULES, onStanding: hear });

  /** Keeps that a machine did not tell how far it is. @param {string} listener */
  const doubt = (listener) => {
    const pool = pools.get(listener);
    if (pool !== undefined) {
      pools.set(listener, { ...pool, isTold: false });
      onChange();
    }
  };

  const preparing = followPreparing({
    timer,
    hidden,
    ask: async (listener, signal) => {
      const heard = await desk.look(listener, signal);
      if (heard.kind === 'given-up') {
        return false;
      }
      if (heard.kind === 'answered' && heard.answer.kind === 'stands') {
        hear(listener, heard.answer.standing);
        onChange();
        return pools.get(listener)?.isPreparing ?? false;
      }
      if (heard.kind === 'signed-out') {
        onSignedOut();
      }
      doubt(listener);
      return heard.kind === 'silent' || heard.kind === 'failed';
    },
  });

  /** Whether a person waits for how far the worktrees of a machine are. @param {string} listener */
  const isWaitedFor = (listener) => desk.cardOf(listener)?.kind === 'form' || desk.isSaved(listener);

  /**
   * Does something with the form of a machine, which alone asks the machine meanwhile.
   * @param {string} listener
   * @param {() => Promise<void>} act
   */
  const alone = async (listener, act) => {
    preparing.leave(listener);
    await act();
    if (isWaitedFor(listener) && pools.get(listener)?.isPreparing) {
      preparing.follow(listener);
    }
  };

  /** @param {string} listener */
  const forget = (listener) => {
    preparing.leave(listener);
    pools.delete(listener);
  };

  return {
    ...desk,

    /** How far the worktrees of a machine are, while a person waits for that; `null` where nothing is known. @param {string} listener */
    pool: (listener) => (isWaitedFor(listener) ? pools.get(listener) ?? null : null),

    /** @param {import('./kanban-control.js').Machine} machine */
    open(machine) {
      forget(machine.listener);
      return alone(machine.listener, () => desk.open(machine));
    },

    /** @type {import('./machine-sealed-desk.js').SealedActs['again']} */
    again: (listener) => alone(listener, () => desk.again(listener)),

    /** @type {import('./machine-sealed-desk.js').SealedActs['save']} */
    save: (listener) => alone(listener, () => desk.save(listener)),

    /** @type {import('./machine-sealed-desk.js').SealedActs['saveAnyway']} */
    saveAnyway: (listener) => alone(listener, () => desk.saveAnyway(listener)),

    /** @type {import('./machine-sealed-desk.js').SealedActs['close']} */
    close(listener) {
      forget(listener);
      desk.close(listener);
    },

    /** Says no more what came of the form of a machine that was saved. @param {string} listener */
    unsay(listener) {
      forget(listener);
      desk.unsay(listener);
    },

    /** Goes on asking once the page is seen again. */
    wake: preparing.wake,

    /** Asks nothing more. */
    stop() {
      preparing.stop();
      desk.stop();
    },
  };
}
