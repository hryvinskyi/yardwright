// @ts-check
/** Whether the person wants the card of the first steps in this browser. */

import { keptChoice } from './kept-choice.js';

/** @typedef {import('./kept-choice.js').KeptChoice<'shown' | 'hidden'>} CardChoice */

/** @param {Window} win @returns {CardChoice} */
export const firstStepsCard = (win) => keptChoice(win, 'yw.first-steps', ['shown', 'hidden']);
