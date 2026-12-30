// @ts-check
/** The labels of the project, where a person adds, changes and deletes them for everybody. */

import { labelNamed } from './kanban-labels.js';
import { keptDesk } from './kept-desk.js';
import { tr } from './translate.js';

/** @typedef {import('./kanban-labels.js').ProjectLabel} ProjectLabel */

/** @typedef {ReturnType<typeof labelDesk>} LabelDesk */

/** @param {import('./kept-desk.js').KeptDeps<ProjectLabel>} deps */
export function labelDesk(deps) {
  const { state, read, make } = keptDesk(deps);
  return {
    state,
    read,

    /**
     * Saves a label. One that takes the place of another is on every item that had it, and has the colour
     * that one has by then, unless the person chose another.
     * @param {import('./kanban-labels.js').Label} label
     * @param {ProjectLabel | null} insteadOf the label it takes the place of; none for a new one
     */
    save: ({ name, colour }, insteadOf) => make(
      {
        method: 'PUT',
        path: '/labels',
        body: {
          name: labelNamed(name),
          ...(colour === insteadOf?.colour ? {} : { colour }),
          ...(insteadOf === null ? {} : { instead_of: insteadOf.name }),
        },
      },
      tr('No answer came, so it may or may not be saved. Save it again as it is: it is saved once.'),
    ),

    /** Deletes a label, and takes it off its items. @param {string} name */
    forget: (name) => make(
      { method: 'DELETE', path: `/labels?${new URLSearchParams({ name })}` },
      tr('No answer came, so it may or may not be deleted. Delete it again to be sure.'),
    ),
  };
}
