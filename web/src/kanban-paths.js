// @ts-check
/**
 * The paths of the board and of the windows over it: which item one shows, and what of a run of that; and the
 * address of a picture that such a window shows.
 */

/** The board's own path. */
export const BOARD = '/ui/kanban';

/** The path of an item's window, before its id. */
const ITEMS = `${BOARD}/items/`;

/**
 * What follows the id of an item in the path of a run of it: a session of the run, a helper of either, or
 * another view of the run and a piece of that.
 */
const RUN = /^([^/]+)(?:\/runs\/([^/]+)(?:(?:\/sessions\/([1-9]\d*))?(?:\/agents\/([^/]+))?|\/(changes|output)(?:\/([^/]+))?))?$/;

/**
 * What of a run the window of an item shows: the steps of its own agent or of a helper of it, those of one
 * `session` of the agent where it names one and of all where not; what the run changed, from one `file` of
 * that on where it names one; or what its programs printed, the `output` of that number where it names one.
 * @typedef {{ run: string, session?: number, helper: string | null, shows?: 'changes' | 'output', file?: string, output?: number }} RunPart
 */

/**
 * What the window of an item shows: the item itself, or what a run of it did.
 * @typedef {{ item: number, part: RunPart | null }} Spot
 */

/**
 * The address of a picture that a member showed the agent of a run.
 * @param {string} run
 * @param {string} key the name of the picture in the run
 */
export const wordPicturePath = (run, key) => `/ui/runs/${encodeURIComponent(run)}/words/pictures/${encodeURIComponent(key)}`;

/** @param {string | undefined} piece of a path @returns {string | null} */
function named(piece) {
  try {
    return piece === undefined ? null : decodeURIComponent(piece);
  } catch {
    return null;
  }
}

/**
 * What an address says of the views of a run beside its steps.
 * @type {Readonly<Record<string, (piece: string | null) => Pick<RunPart, 'shows' | 'file' | 'output'>>>}
 */
const VIEWS = Object.freeze({
  changes: (file) => ({ shows: 'changes', ...(file === null ? {} : { file }) }),
  output: (piece) => {
    const output = Number(piece);
    return { shows: 'output', ...(Number.isSafeInteger(output) && output > 0 ? { output } : {}) };
  },
});

/**
 * What the window that a path opens shows; `null` for any other path.
 * @param {string} path
 * @returns {Spot | null}
 */
export function spotAt(path) {
  const [, id, runPiece, sessionPiece, helperPiece, view, piece] = (path.startsWith(ITEMS) ? RUN.exec(path.slice(ITEMS.length)) : null) ?? [];
  const item = Number(id);
  const session = sessionPiece === undefined ? undefined : Number(sessionPiece);
  if (!Number.isSafeInteger(item) || item <= 0 || (session !== undefined && !Number.isSafeInteger(session))) {
    return null;
  }
  const run = named(runPiece);
  const shown = view === undefined ? {} : VIEWS[view]?.(named(piece));
  return { item, part: run === null ? null : { run, ...(session === undefined ? {} : { session }), helper: named(helperPiece), ...shown } };
}

/**
 * The path of a window.
 * @param {Spot} spot
 * @returns {string}
 */
export function pathOf({ item, part }) {
  const own = part === null ? '' : `/runs/${encodeURIComponent(part.run)}`;
  const session = part?.session === undefined ? '' : `/sessions/${part.session}`;
  const helper = part === null || part.helper === null ? '' : `/agents/${encodeURIComponent(part.helper)}`;
  const piece = part?.file ?? part?.output;
  const view = part?.shows === undefined ? '' : `/${part.shows}${piece === undefined ? '' : `/${encodeURIComponent(piece)}`}`;
  return `${ITEMS}${item}${own}${session}${helper}${view}`;
}
