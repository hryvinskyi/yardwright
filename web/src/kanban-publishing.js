// @ts-check
/**
 * Which of the items nobody holds the project opens an issue for in its tracker. Pure.
 */

/**
 * Whether an issue opens for an item of this severity, `''` for none, without anyone asking.
 * @param {import('./kanban-cards.js').Tracker | null} tracker
 * @param {string} severity
 * @returns {boolean}
 */
export const opensIssue = (tracker, severity) => tracker !== null && (tracker.always || tracker.severities.includes(severity));
