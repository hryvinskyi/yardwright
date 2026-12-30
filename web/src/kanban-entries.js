// @ts-check
/**
 * The steps of a run made into what a person reads: a call with what it answered and the files it
 * changed is one entry, and so is a helper from its start to its end. Also what the agent does now.
 * Pure, so it is proven without a page.
 */


/** @typedef {import('./kanban-steps.js').Step} Step */
/** @typedef {import('./kanban-steps.js').StepBody} StepBody */
/** @typedef {import('./kanban-steps.js').StepText} StepText */
/** @typedef {import('./kanban-wishes.js').ReviewWish} ReviewWish */

/**
 * @template {StepBody['kind']} K
 * @typedef {{ [P in K]: { kind: P } & Extract<StepBody, { kind: P }> }[K]} Body
 */

/**
 * A file and what became of it.
 * @typedef {{ path: string, change: import('./kanban-steps.js').FileChange, diff: StepText | null }} Edit
 */

/**
 * What a person reads as one thing. A call has ended once `ended` says when. `asked` is whom the person
 * asked for a review; `null` for one they did not ask for, and when that is not among the steps read.
 * @typedef {{ kind: 'state', state: import('./kanban-runs.js').RunState, round: number, program: string | null }
 *   | { kind: 'said', text: StepText }
 *   | { kind: 'review', review: import('./kanban-steps.js').Review, asked: ReviewWish | null }
 *   | { kind: 'not_reviewed', why: import('./kanban-steps.js').WhyNotReviewed, asked: ReviewWish | null }
 *   | { kind: 'thought', text: StepText | null, tookMs: number | null }
 *   | { kind: 'plan', entries: Body<'planned'>['entries'] }
 *   | {
 *     kind: 'call',
 *     tool: string,
 *     does: import('./kanban-steps.js').ToolKind,
 *     title: string,
 *     input: StepText | null,
 *     ended: Date | null,
 *     answer: Omit<Body<'answered'>, 'kind' | 'call'> | null,
 *     edits: readonly Edit[],
 *     left: boolean,
 *   }
 *   | { kind: 'edit', edit: Edit }
 *   | {
 *     kind: 'helper',
 *     helper: string,
 *     role: string,
 *     title: string,
 *     end: { state: import('./kanban-steps.js').HelperEnd, summary: StepText | null } | null,
 *   }
 *   | { kind: 'task', text: StepText }
 *   | { kind: 'result', state: import('./kanban-steps.js').HelperEnd, text: StepText | null }
 *   | { kind: 'check', name: string, passed: boolean, hadToFail: boolean, output: StepText, whole: number | null }
 *   | { kind: 'asked', text: StepText }
 *   | { kind: 'told', text: StepText, pictures: readonly import('./kanban-steps.js').WordPicture[] } & import('./kanban-wishes.js').AskedFor
 *   | Body<'went_back'>
 *   | { kind: 'cut' }
 *   | { kind: 'lost' }} What
 */

/**
 * @typedef {object} Entry
 * @property {number} seq the number of the step it began with, which names it for good
 * @property {Date} at
 * @property {What} what
 */

/**
 * What a person reads, of one kind.
 * @template {What['kind']} K
 * @typedef {{ [P in K]: { kind: P } & Extract<What, { kind: P }> }[K]} WhatOf
 */

/** @typedef {Extract<What, { kind: 'call' }>} Call */
/** @typedef {Extract<What, { kind: 'helper' }>} HelperEntry */

/**
 * Whether a call goes on: nothing ended it, and the agent that made it is not gone.
 * @param {Call} call
 * @returns {boolean}
 */
export const isUnderWay = ({ ended, left }) => ended === null && !left;

/**
 * Makes entries of steps, one step after another.
 * @param {string | null} helper whose steps they are; `null` for the run's own agent
 */
function reading(helper) {
  /** @type {Entry[]} */
  const entries = [];
  /** Where the latest call or helper of a name stands among them. @type {Map<string, number>} */
  const places = new Map();
  /** The review that was asked for last. @type {ReviewWish | null} */
  let asked = null;

  /** @param {Step} step @param {What} what @param {string} [name] what later steps call it */
  const add = ({ seq, at }, what, name) => {
    if (name !== undefined) {
      places.set(name, entries.length);
    }
    entries.push({ seq, at, what });
  };

  /**
   * Changes the entry a later step is about. One whose beginning is not among the steps read is left
   * out: it is told once those steps are read.
   * @template {What['kind']} K
   * @param {string | null} name
   * @param {K} kind
   * @param {(what: Extract<What, { kind: K }>) => What} change
   * @returns {boolean} whether the entry is there
   */
  const amend = (name, kind, change) => {
    const place = name === null ? undefined : places.get(name);
    const entry = place === undefined ? undefined : entries[place];
    if (place === undefined || entry === undefined || entry.what.kind !== kind) {
      return false;
    }
    entries[place] = { ...entry, what: change(/** @type {Extract<What, { kind: K }>} */ (entry.what)) };
    return true;
  };

  /**
   * Adds what divides the steps of one agent from those of the next: the calls still open before it
   * were left by an agent that is gone.
   * @param {Step} step
   * @param {What} what
   */
  const divide = (step, what) => {
    entries.forEach((entry, place) => {
      if (entry.what.kind === 'call' && isUnderWay(entry.what)) {
        entries[place] = { ...entry, what: { ...entry.what, left: true } };
      }
    });
    add(step, what);
  };

  /** @type {{ [K in StepBody['kind']]: (body: Body<K>, step: Step) => void }} */
  const read = {
    entered: ({ state, round, program }, step) => divide(step, { kind: 'state', state, round, program }),
    said: ({ text, review }, step) => add(
      step,
      review === null ? { kind: 'said', text } : { kind: 'review', review, asked: review.onRequest === null ? null : asked },
    ),
    not_reviewed: ({ why }, step) => add(step, { kind: 'not_reviewed', why, asked }),
    thought: ({ text, tookMs }, step) => {
      if (text !== null || tookMs !== null) {
        add(step, { kind: 'thought', text, tookMs });
      }
    },
    planned: ({ entries: plan }, step) => add(step, { kind: 'plan', entries: plan }),
    called: ({ call, tool, does, title, input }, step) => add(
      step,
      { kind: 'call', tool, does, title, input, ended: null, answer: null, edits: [], left: false },
      `call ${call}`,
    ),
    answered: ({ call, failed, exit, refused, output }, step) => {
      amend(`call ${call}`, 'call', (what) => ({ ...what, ended: step.at, answer: { failed, exit, refused, output } }));
    },
    edited: ({ call, path, change, diff }, step) => {
      const edit = { path, change, diff };
      const known = amend(
        call === null ? null : `call ${call}`,
        'call',
        (what) => ({ ...what, ended: step.at, edits: [...what.edits, edit] }),
      );
      if (!known) {
        add(step, { kind: 'edit', edit });
      }
    },
    helper_started: (body, step) => {
      if (body.helper === helper) {
        add(step, { kind: 'task', text: body.task });
      } else {
        add(step, { kind: 'helper', helper: body.helper, role: body.role, title: body.title, end: null }, `helper ${body.helper}`);
      }
    },
    helper_ended: ({ helper: ended, state, summary }, step) => {
      if (ended === helper) {
        add(step, { kind: 'result', state, text: summary });
      } else {
        amend(`helper ${ended}`, 'helper', (what) => ({ ...what, end: { state, summary } }));
      }
    },
    checked: ({ name, passed, hadToFail, output, whole }, step) => add(step, { kind: 'check', name, passed, hadToFail, output, whole }),
    asked: ({ text }, step) => add(step, { kind: 'asked', text }),
    told: (body, step) => {
      asked = body.forReviewer ?? asked;
      add(step, body);
    },
    went_back: (body, step) => divide(step, body),
    cut_off: (_, step) => divide(step, { kind: 'cut' }),
    lost: (_, step) => divide(step, { kind: 'lost' }),
  };

  return {
    entries,
    /** @template {StepBody['kind']} K @param {Omit<Step, 'body'> & { body: Body<K> }} step */
    take: (step) => {
      read[step.body.kind](step.body, step);
    },
  };
}

/**
 * What a person reads of the steps, in the order it began.
 * @param {readonly Step[]} steps by their numbers
 * @param {string | null} helper whose steps they are; `null` for the run's own agent
 * @returns {readonly Entry[]}
 */
export function entriesOf(steps, helper) {
  const { entries, take } = reading(helper);
  steps.forEach(take);
  return entries;
}

/**
 * How many lines a change adds and takes away; `null` when a part of it was left out.
 * @param {StepText} diff
 * @returns {{ added: number, removed: number } | null}
 */
export function linesChanged({ start, leftOut }) {
  const lines = start.split('\n');
  const count = (/** @type {string} */ sign) => lines.filter((line) => line.startsWith(sign)).length;
  return leftOut > 0 ? null : { added: count('+'), removed: count('-') };
}

/** @param {What} what @returns {what is Call | HelperEntry} */
const isOpen = (what) => (what.kind === 'call' && isUnderWay(what)) || (what.kind === 'helper' && what.end === null);

/**
 * What an agent at work does now: the last call or helper that has not ended, or `on: null` while it
 * thinks about what to do next. `null` before its first step.
 * @param {readonly Entry[]} entries
 * @returns {{ on: Call | HelperEntry | null, since: Date } | null}
 */
export function doingNow(entries) {
  const last = entries.at(-1);
  if (last === undefined) {
    return null;
  }
  for (let place = entries.length - 1; place >= 0; place -= 1) {
    const { what, at } = entries[place] ?? last;
    if (isOpen(what)) {
      return { on: what, since: at };
    }
  }
  const { what, at } = last;
  return { on: null, since: what.kind === 'call' && what.ended !== null ? what.ended : at };
}
