// @ts-check
/** Whose files are offered to who writes of an item. Pure. */

import { filesIn } from './files-place.js';
import { repositoriesOf } from './kanban-start.js';

/**
 * The files of the repositories its areas are in, those on the machine of the viewer's own run first: the
 * run they started last that says where it works.
 * @param {Pick<import('./kanban-item.js').Item, 'areas' | 'runs'>} item
 */
export const filesOfItem = ({ areas, runs }) => filesIn(
  repositoriesOf(areas.map(({ full }) => full)),
  runs.find(({ mine, machine }) => mine && machine !== null)?.machine?.id ?? null,
);
