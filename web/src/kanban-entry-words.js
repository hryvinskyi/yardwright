// @ts-check
/**
 * What the page itself says in an entry of a session: of a call that was refused, whether it can be
 * allowed, and of a review, what it came to. Pure.
 */

/** @typedef {import('./kanban-references.js').Link} Link */
/** @typedef {import('./kanban-references.js').LinkedText} LinkedText */
/** @typedef {import('./kanban-steps.js').Refusal} Refusal */

/** @param {string} text @param {Link | null} [link] */
const piece = (text, link = null) => ({ text, link });

/**
 * What is said of each refusal, given where the commands of the run's machine are changed.
 * @type {Readonly<Record<Refusal, (commands: Link | null) => LinkedText>>}
 */
const REFUSALS = Object.freeze({
  can_allow: (commands) => [
    piece('Nobody can allow one action while the agent works. Once this run is over, add the command '),
    ...(commands === null
      ? [piece('to “commands” in the run settings on this machine')]
      : [piece('in '), piece('“Commands…”', commands), piece(' of this machine')]),
    piece(', and later runs may use it.'),
  ],
  never: () => [piece('No setting allows this.')],
  unknown: () => [],
});

/**
 * What the person who runs an agent can do about a call that was refused; nothing where nobody knows why it was.
 * @param {Refusal} refused
 * @param {Link | null} commands where the commands of the run's machine are changed; `null` when that takes
 *   its files
 * @returns {LinkedText}
 */
export const refusalWords = (refused, commands) => REFUSALS[refused](commands);

/** @type {Readonly<Record<import('./kanban-steps.js').ReviewDecision, string>>} */
const DECIDED = Object.freeze({ approve: 'Approved', revise: 'Asked for changes' });

/**
 * What a review came to, and how many of its findings are missing; `null` when none is.
 * @param {import('./kanban-steps.js').Review} review
 * @returns {{ decided: string, missing: string | null }}
 */
export function reviewWords({ decision, findings, leftOut }) {
  const foundNothing = decision === 'approve' && findings.length === 0 && leftOut === 0;
  return {
    decided: foundNothing ? 'Approved. It found nothing to change.' : DECIDED[decision],
    missing: leftOut === 0 ? null : `${leftOut} more ${leftOut === 1 ? 'is' : 'are'} not kept here.`,
  };
}
