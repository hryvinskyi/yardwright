// @ts-check
/**
 * The paths of the board and of the windows over it: which item one shows, and what of a run of that; and the
 * address of a picture that such a window shows.
 */

/** The board's own path. */
export const BOARD = '/ui/kanban';

/** The path of an item's window, before its id. */
const ITEMS = `${BOARD}/items/`;

/** What follows the id of an item in the path of a run of it, of a helper of that run, or of another view of the run and a part of that. */
const SESSION = /^([^/]+)(?:\/runs\/([^/]+)(?:\/agents\/([^/]+)|\/(changes|output)(?:\/([^/]+))?)?)?$/;

/**
 * What of a run the window of an item shows: the steps of its own agent or of a helper of it; what the
 * run changed, from one `file` of that on where it names one; or what its programs printed, the `output`
 * of that number where it names one.
 * @typedef {{ run: string, helper: string | null, shows?: 'changes' | 'output', file?: string, output?: number }} Session
 */

/**
 * What the window of an item shows: the item itself, or what a run of it did.
 * @typedef {{ item: number, session: Session | null }} Spot
 */

/**
 * The address of a picture that a member showed the agent of a run.
 * @param {string} run
 * @param {string} key the name of the picture in the run
 */
export const wordPicturePath = (run, key) => `/ui/runs/${encodeURIComponent(run)}/words/pictures/${encodeURIComponent(key)}`;

/** @param {string | undefined} part of a path @returns {string | null} */
function named(part) {
  try {
    return part === undefined ? null : decodeURIComponent(part);
  } catch {
    return null;
  }
}

/**
 * What an address says of the views of a run beside its steps.
 * @type {Readonly<Record<string, (part: string | null) => Pick<Session, 'shows' | 'file' | 'output'>>>}
 */
const VIEWS = Object.freeze({
  changes: (file) => ({ shows: 'changes', ...(file === null ? {} : { file }) }),
  output: (part) => {
    const output = Number(part);
    return { shows: 'output', ...(Number.isSafeInteger(output) && output > 0 ? { output } : {}) };
  },
});

/**
 * What the window that a path opens shows; `null` for any other path.
 * @param {string} path
 * @returns {Spot | null}
 */
export function spotAt(path) {
  const [, id, runPart, helperPart, view, part] = (path.startsWith(ITEMS) ? SESSION.exec(path.slice(ITEMS.length)) : null) ?? [];
  const item = Number(id);
  if (!Number.isSafeInteger(item) || item <= 0) {
    return null;
  }
  const run = named(runPart);
  const shown = view === undefined ? {} : VIEWS[view]?.(named(part));
  return { item, session: run === null ? null : { run, helper: named(helperPart), ...shown } };
}

/**
 * The path of a window.
 * @param {Spot} spot
 * @returns {string}
 */
export function pathOf({ item, session }) {
  const own = session === null ? '' : `/runs/${encodeURIComponent(session.run)}`;
  const helper = session === null || session.helper === null ? '' : `/agents/${encodeURIComponent(session.helper)}`;
  const part = session?.file ?? session?.output;
  const view = session?.shows === undefined ? '' : `/${session.shows}${part === undefined ? '' : `/${encodeURIComponent(part)}`}`;
  return `${ITEMS}${item}${own}${helper}${view}`;
}
