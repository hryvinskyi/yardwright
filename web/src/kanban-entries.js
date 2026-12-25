// @ts-check
/**
 * The steps of a run made into what a person reads: a call with what it answered and the files it
 * changed is one entry, and so is a helper from its start to its end. Also which entries a person
 * asked to see, and what the agent does now. Pure, so it is proven without a page.
 */

/** @typedef {import('./kanban-steps.js').Step} Step */
/** @typedef {import('./kanban-steps.js').StepBody} StepBody */
/** @typedef {import('./kanban-steps.js').StepText} StepText */

/**
 * @template {StepBody['kind']} K
 * @typedef {Extract<StepBody, { kind: K }>} Body
 */

/**
 * A file and what became of it.
 * @typedef {{ path: string, change: import('./kanban-steps.js').FileChange, diff: StepText | null }} Edit
 */

/**
 * What a person reads as one thing. A call has ended once `ended` says when.
 * @typedef {{ kind: 'state', state: import('./kanban-runs.js').RunState, round: number, program: string | null }
 *   | { kind: 'said', text: StepText }
 *   | { kind: 'thought', text: StepText | null, tookMs: number | null }
 *   | { kind: 'plan', entries: Body<'planned'>['entries'] }
 *   | {
 *     kind: 'call',
 *     tool: string,
 *     does: import('./kanban-steps.js').ToolKind,
 *     title: string,
 *     input: StepText | null,
 *     ended: Date | null,
 *     answer: { failed: boolean, exit: number | null, output: StepText } | null,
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
 *   | { kind: 'check', name: string, passed: boolean, output: StepText }
 *   | { kind: 'asked', text: StepText }
 *   | { kind: 'told', text: StepText }
 *   | { kind: 'cut' }
 *   | { kind: 'lost' }} What
 */

/**
 * @typedef {object} Entry
 * @property {number} seq the number of the step it began with, which names it for good
 * @property {Date} at
 * @property {What} what
 */

/** @typedef {Extract<What, { kind: 'call' }>} Call */
/** @typedef {Extract<What, { kind: 'helper' }>} HelperEntry */

/** What a person can ask to see of a run. @typedef {'all' | 'messages' | 'commands' | 'files' | 'helpers'} Group */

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
    said: ({ text }, step) => add(step, { kind: 'said', text }),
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
    answered: ({ call, failed, exit, output }, step) => {
      amend(`call ${call}`, 'call', (what) => ({ ...what, ended: step.at, answer: { failed, exit, output } }));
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
    checked: ({ name, passed, output }, step) => add(step, { kind: 'check', name, passed, output }),
    asked: ({ text }, step) => add(step, { kind: 'asked', text }),
    told: ({ text }, step) => add(step, { kind: 'told', text }),
    cut_off: (_, step) => divide(step, { kind: 'cut' }),
    lost: (_, step) => divide(step, { kind: 'lost' }),
  };

  return {
    entries,
    /** @template {StepBody['kind']} K @param {Step & { body: Body<K> }} step */
    take: (step) => {
      /** @type {(body: Body<K>, step: Step) => void} */
      const take = read[/** @type {K} */ (step.body.kind)];
      take(step.body, step);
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

/** @type {Readonly<Record<import('./kanban-steps.js').ToolKind, Group | null>>} */
const GROUP_OF_TOOL = Object.freeze({ read: 'files', search: 'files', edit: 'files', run: 'commands', web: null, other: null });

/**
 * The group each kind of entry belongs to; `null` for one that is in none and shows only among
 * everything.
 * @type {Readonly<Record<Exclude<What['kind'], 'call'>, Group | null>>}
 */
const GROUP_OF = Object.freeze({
  state: null,
  said: 'messages',
  thought: 'messages',
  plan: 'messages',
  edit: 'files',
  helper: 'helpers',
  task: 'messages',
  result: 'messages',
  check: 'commands',
  asked: 'messages',
  told: 'messages',
  cut: null,
  lost: null,
});

/** The kinds that divide the others, so they stay in sight whatever group is asked for. @type {ReadonlySet<What['kind']>} */
const DIVIDERS = new Set(/** @type {const} */ (['state', 'cut', 'lost']));

/** @param {What} what @returns {Group | null} */
const groupOf = (what) => (what.kind === 'call' ? GROUP_OF_TOOL[what.does] : GROUP_OF[what.kind]);

/** @param {StepText | null | undefined} text @returns {string[]} */
const wordsOf = (text) => (text === null || text === undefined ? [] : [text.start, text.end]);

/** @param {Edit} edit */
const wordsOfEdit = ({ path, diff }) => [path, ...wordsOf(diff)];

/**
 * The words each kind of entry is found by.
 * @type {{ [K in What['kind']]: (what: Extract<What, { kind: K }>) => string[] }}
 */
const WORDS = {
  state: () => [],
  said: ({ text }) => wordsOf(text),
  thought: ({ text }) => wordsOf(text),
  plan: ({ entries }) => entries.map(({ text }) => text),
  call: ({ tool, title, input, answer, edits }) => [tool, title, ...wordsOf(input), ...wordsOf(answer?.output), ...edits.flatMap(wordsOfEdit)],
  edit: ({ edit }) => wordsOfEdit(edit),
  helper: ({ role, title, end }) => [role, title, ...wordsOf(end?.summary)],
  task: ({ text }) => wordsOf(text),
  result: ({ text }) => wordsOf(text),
  check: ({ name, output }) => [name, ...wordsOf(output)],
  asked: ({ text }) => wordsOf(text),
  told: ({ text }) => wordsOf(text),
  cut: () => [],
  lost: () => [],
};

/**
 * @template {What['kind']} K
 * @param {Extract<What, { kind: K }>} what
 * @param {string} words in lower case
 * @returns {boolean}
 */
function holds(what, words) {
  /** @type {(what: Extract<What, { kind: K }>) => string[]} */
  const said = WORDS[/** @type {K} */ (what.kind)];
  return said(what).some((text) => text.toLowerCase().includes(words));
}

/**
 * What a person asked to see: a group of entries, and words to find in them.
 * @typedef {{ group: Group, find: string }} Asked
 */

/**
 * Whether anything is left out of what a person sees.
 * @param {Asked} asked
 * @returns {boolean}
 */
export const isNarrowed = ({ group, find }) => group !== 'all' || find.trim() !== '';

/**
 * The entries a person asked to see.
 * @param {readonly Entry[]} entries
 * @param {Asked} asked
 * @returns {readonly Entry[]}
 */
export function seenOf(entries, { group, find }) {
  const words = find.trim().toLowerCase();
  return entries.filter(({ what }) => (
    words === '' && (group === 'all' || DIVIDERS.has(what.kind) || groupOf(what) === group)
  ) || (words !== '' && (group === 'all' || groupOf(what) === group) && holds(what, words)));
}

/**
 * How many entries each group has.
 * @param {readonly Entry[]} entries
 * @returns {ReadonlyMap<Group, number>}
 */
export function groupSizes(entries) {
  /** @type {Map<Group, number>} */
  const sizes = new Map();
  for (const { what } of entries) {
    const group = groupOf(what);
    if (group !== null) {
      sizes.set(group, (sizes.get(group) ?? 0) + 1);
    }
  }
  return sizes;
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
