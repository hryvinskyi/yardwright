// @ts-check
/**
 * The sessions of a run, to read the steps of one of them alone: which one an address chooses, whose
 * steps are read then, and what each is called.
 */

import { agentWords } from './kanban-pairs.js';
import { tr, trCount } from './translate.js';

/** @typedef {import('./kanban-context.js').AgentSession} AgentSession */
/** @typedef {import('./kanban-paths.js').RunPart} RunPart */
/** What of a run its sessions are told by. @typedef {Pick<import('./kanban-item.js').Run, 'run' | 'agentSession' | 'sessions' | 'sessionNames'>} Run */

/**
 * What an address chooses of the sessions of a run: all of them, one, or a number that no session has.
 * @typedef {{ kind: 'all' } | { kind: 'one', session: AgentSession } | { kind: 'unknown', number: number }} Chosen
 */

/**
 * One line of the list of sessions.
 * @typedef {object} SessionRow
 * @property {RunPart} part what of the run it leads to
 * @property {string} title
 * @property {string} says what stands under the title
 * @property {string} full all of it, for where the line is too short
 * @property {import('./kanban-entry-view.js').HelperState | null} state how the agent stands, in the session it is in
 * @property {Date | null} began when a session before or after that one began
 * @property {boolean} on whether its steps are shown
 */

/** What a session goes by. @param {Pick<Run, 'sessionNames'>} run @param {number} number @returns {string} */
export const sessionTitle = ({ sessionNames }, number) => sessionNames.get(number) ?? tr('Session {number}', { number });

/**
 * What an address chooses. The only session of a run is all of the run.
 * @param {Run} run
 * @param {Pick<RunPart, 'session'>} part
 * @returns {Chosen}
 */
export function chosenOf({ sessions }, { session: number }) {
  if (number === undefined) {
    return { kind: 'all' };
  }
  const session = sessions.find((one) => one.number === number);
  if (session === undefined) {
    return { kind: 'unknown', number };
  }
  return sessions.length === 1 ? { kind: 'all' } : { kind: 'one', session };
}

/**
 * Whose steps are read for an address. One with a session that the run does not have reads those of the
 * whole run: what else the window shows of a run hangs on them.
 * @param {Run} run
 * @param {RunPart} part
 * @returns {import('./kanban-feed.js').Whose}
 */
export function whoseSteps(run, { helper, ...part }) {
  const chosen = chosenOf(run, part);
  return {
    run: run.run,
    ...(chosen.kind === 'one' ? { session: chosen.session.number } : {}),
    helper: chosen.kind === 'unknown' ? null : helper,
  };
}

/** Whether the agent works among the steps chosen, and hears there what it is told. @param {Pick<Run, 'agentSession'>} run @param {Chosen} chosen @returns {boolean} */
export const isWhereItWorks = ({ agentSession }, chosen) => chosen.kind === 'all'
  || (chosen.kind === 'one' && chosen.session.number === agentSession?.number);

/**
 * The lines to choose from: all steps, and then each session by its number. None for a run with less than
 * two sessions.
 * @param {Run} run
 * @param {RunPart} part what is shown now
 * @param {boolean} working whether an agent of the run is
 * @returns {readonly SessionRow[]}
 */
export function sessionRows(run, part, working) {
  const { sessions, agentSession } = run;
  if (sessions.length < 2) {
    return [];
  }
  const count = trCount('{count} session', '{count} sessions', sessions.length);
  return [
    {
      part: { run: run.run, helper: null },
      title: tr('All'),
      says: count,
      full: tr('All steps of {count}', { count }),
      state: null,
      began: null,
      on: part.session === undefined && part.helper === null,
    },
    ...[...sessions].sort((one, other) => one.number - other.number).map(({ number, agent, profile, beganAt }) => {
      const isNow = number === agentSession?.number;
      const title = sessionTitle(run, number);
      return {
        part: { run: run.run, session: number, helper: null },
        title,
        says: profile ?? agent.program,
        full: [title, profile, agentWords(agent)].filter((words) => words !== null).join(' · '),
        state: isNow ? { words: working ? tr('At work') : tr('Not at work'), atWork: working, bad: false } : null,
        began: isNow ? null : beganAt,
        on: part.session === number && part.helper === null,
      };
    }),
  ];
}
