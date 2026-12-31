// @ts-check
/** What the forms that change what a machine executes say alike. Pure. */

import { tr } from './translate.js';

/** What is said of something that only the file shows. */
export const IN_FILE = tr('The file sets this in a way that this form does not show. Change it on the machine.');

/** What the file is told to say where the form cannot show that. */
export const NOT_SHOWN = tr('something that this form does not show');

/** What the file is told to say where it says nothing. */
export const NOTHING = tr('nothing');

/** What the file is told to say of how many worktrees there are where it has no pool. */
export const NO_POOL = tr('no pool');

/** What is said at a row that is made of none of the file, or of one that another row is made of too. */
export const ORIGIN_UNKNOWN = tr('The machine does not know which row of its file this was. Remove it and add it again.');

/** What a text with hidden signs is said to be. */
export const HIDDEN_SIGNS = tr('There are signs here that you do not see. This may be something else than it reads.');
