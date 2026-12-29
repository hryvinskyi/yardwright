// @ts-check
/**
 * Whose files a person can call by `@` in a field, and which of their machines is asked for them. A field
 * says it by its attributes: `data-files-of` names a run or the repositories the writing is about, and
 * `data-files-near` the machine of a run. Nobody else writes or reads these attributes. Pure, so a test
 * reaches it without a page.
 */

/** @typedef {import('./kanban-control.js').Machine} Machine */

/** The files of a run; `near` is the machine it works on, where it is known. @typedef {{ kind: 'run', run: string, near: string | null }} OfRun */

/**
 * The files of repositories, which are none where nobody named one; `near` is the machine that is asked
 * first, where there is one.
 * @typedef {{ kind: 'in', repositories: readonly string[], near: string | null }} InRepositories
 */

/** Whose files a field is about. @typedef {OfRun | InRepositories} Whose */

/** What a field is given to say it. @typedef {{ 'data-files-of': string, 'data-files-near': string | undefined }} FilesAttributes */

/** @param {string} of @param {string | null} near @returns {FilesAttributes} */
const attributes = (of, near) => ({ 'data-files-of': of, 'data-files-near': near ?? undefined });

/**
 * For a field whose words go to a run.
 * @param {string} run
 * @param {string | null} machine the one it works on
 */
export const filesOfRun = (run, machine) => attributes(`run:${run}`, machine);

/**
 * For a field about work in some repositories.
 * @param {readonly string[]} repositories
 * @param {string | null} machine the one that is asked first
 */
export const filesIn = (repositories, machine) => attributes(`in:${repositories.join(' ')}`, machine);

/** How each kind is read. @type {Readonly<Record<string, (named: string, near: string | null) => Whose>>} */
const KINDS = Object.freeze({
  run: (run, near) => ({ kind: 'run', run, near }),
  in: (named, near) => ({ kind: 'in', repositories: named.split(' ').filter((one) => one !== ''), near }),
});

/**
 * Whose files a field is about; `null` for a field that has none.
 * @param {Readonly<Record<string, string | undefined>>} data the `data-` attributes of the field
 * @returns {Whose | null}
 */
export function whoseFiles({ filesOf = '', filesNear }) {
  const end = Math.max(filesOf.indexOf(':'), 0);
  const kind = filesOf.slice(0, end);
  return Object.hasOwn(KINDS, kind) ? KINDS[kind]?.(filesOf.slice(end + 1), filesNear ?? null) ?? null : null;
}

/**
 * Why no machine can be asked: nothing listens; nobody listens for the repositories that were named; the
 * yw there does not name files; no repository was named, and the machines listen for several; or several
 * were named, and they listen for more than one of them.
 * @typedef {{ is: 'deaf' } | { is: 'unheard', repositories: readonly string[] } | { is: 'old', host: string }
 *   | { is: 'unnamed' } | { is: 'several' }} NoPlace
 */

/**
 * Where the files are asked for: the address of the questions under the API of the page, and the name of
 * the machine that answers; or why nowhere.
 * @typedef {{ kind: 'there', asks: string, host: string } | { kind: 'none', why: NoPlace }} Place
 */

/** @param {NoPlace} why @returns {Place} */
const none = (why) => ({ kind: 'none', why });

/** @param {string} one @param {string} other */
const inOrder = (one, other) => Number(one > other) - Number(one < other);

/**
 * The checkout to ask: one that names files goes first, then one on the machine `near`, then the first by
 * the name of its machine. Its own key decides last, so that it stays the same one from look to look.
 * @param {readonly Machine[]} checkouts
 * @param {string | null} near
 * @returns {Machine | undefined}
 */
const chosenOf = (checkouts, near) => [...checkouts].sort((one, other) => Number(other.namesFiles) - Number(one.namesFiles)
  || Number(other.id === near) - Number(one.id === near)
  || inOrder(one.host, other.host)
  || inOrder(one.listener, other.listener))[0];

/**
 * @param {readonly Machine[]} checkouts
 * @param {string | null} near
 * @param {(checkout: Machine) => string} asksOf
 * @param {NoPlace} why there is no place where there is no checkout
 * @returns {Place}
 */
function placeAmong(checkouts, near, asksOf, why) {
  const chosen = chosenOf(checkouts, near);
  if (chosen === undefined) {
    return none(why);
  }
  const { host } = chosen;
  return chosen.namesFiles ? { kind: 'there', asks: asksOf(chosen), host } : none({ is: 'old', host });
}

/**
 * The server chooses among the checkouts on the machine of a run by itself, so the run is what it is asked by.
 * @param {OfRun} whose
 * @param {readonly Machine[]} machines
 */
const placeOfRun = ({ run, near }, machines) => placeAmong(
  machines.filter(({ id }) => id === near),
  near,
  () => `/runs/${encodeURIComponent(run)}/asks`,
  { is: 'deaf' },
);

/** @param {InRepositories} whose @param {readonly Machine[]} machines */
function placeIn({ repositories, near }, machines) {
  const heard = [...new Set(machines.map(({ repository }) => repository))];
  const isNamed = repositories.length > 0;
  const those = isNamed ? repositories.filter((one) => heard.includes(one)) : heard;
  if (those.length > 1) {
    return none({ is: isNamed ? 'several' : 'unnamed' });
  }
  return placeAmong(
    machines.filter(({ repository }) => repository === those[0]),
    near,
    ({ listener }) => `/run-listeners/${encodeURIComponent(listener)}/asks`,
    machines.length === 0 ? { is: 'deaf' } : { is: 'unheard', repositories },
  );
}

/**
 * Where the files a field is about are asked for.
 * @param {Whose} whose
 * @param {readonly Machine[]} machines the checkouts of the person that listen
 * @returns {Place}
 */
export const placeOf = (whose, machines) => (whose.kind === 'run' ? placeOfRun(whose, machines) : placeIn(whose, machines));
