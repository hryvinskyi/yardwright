// @ts-check
/**
 * The form a project is named and coloured in: what the person typed, over the look they began from.
 * While they type, somebody else may give the project another look. A form nobody touched shows that one;
 * what a person typed stays, and they choose which of the two the project keeps.
 */

/** @typedef {import('./project-gateway.js').Look} Look */

/**
 * @typedef {object} LookDraft
 * @property {Look} seen the look the person began from, which the change is made in place of
 * @property {string} typed the name as it stands in its field
 * @property {Look['colour']} colour
 */

/** @param {Look} one @param {Look} other */
const isSame = (one, other) => one.name === other.name && one.colour === other.colour;

/** A form that nobody touched yet. @param {Look} seen @returns {LookDraft} */
export const begun = (seen) => ({ seen, typed: seen.name ?? '', colour: seen.colour });

/** The look the form asks for: a name of blanks is none. @param {LookDraft} draft @returns {Look} */
export const lookOf = ({ typed, colour }) => ({ name: typed.trim() === '' ? null : typed.trim(), colour });

/** @param {LookDraft} draft @param {string} typed @returns {LookDraft} */
export const namedAs = (draft, typed) => ({ ...draft, typed });

/** @param {LookDraft} draft @param {Look['colour']} colour @returns {LookDraft} */
export const colouredAs = (draft, colour) => ({ ...draft, colour });

/** Whether the form asks for nothing new. @param {LookDraft} draft */
export const isUntouched = (draft) => isSame(lookOf(draft), draft.seen);

/**
 * The form once the project looks as `now` says.
 * @param {LookDraft} draft
 * @param {Look} now
 * @returns {LookDraft}
 */
export const followed = (draft, now) => {
  if (isSame(draft.seen, now)) {
    return draft;
  }
  return isUntouched(draft) || isSame(lookOf(draft), now) ? begun(now) : draft;
};

/** Whether the project got another look since the person began. @param {LookDraft} draft @param {Look} now */
export const isMeanwhile = ({ seen }, now) => !isSame(seen, now);
