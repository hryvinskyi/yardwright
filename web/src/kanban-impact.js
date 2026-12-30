// @ts-check
/**
 * What the branches of an item change and whom that reaches, as the server reads it out of the published
 * graphs of code: parsed, and put under the definitions that changed. A word of the server that this page
 * does not know is kept as it came, and nothing it stands on counts as proven.
 */

import { branch, link, ticket } from './kanban-references.js';
import { ContractError, count, flag, list, nullable, oneOf, oneWay, record, text } from './shape.js';

/** @template T @typedef {import('./shape.js').Parse<T>} Parse */
/** @typedef {import('./kanban-references.js').Link} Link */
/** @typedef {import('./kanban-references.js').Named} Named */

/**
 * A place in the code. `repository` is named when it is not the one of the branch, and `link` is `null`
 * where nothing shows the file.
 * @typedef {{ repository: string | null, path: string, line: number | null, link: Link | null }} Spot
 */

/** A definition that the rest of the answer names by its number. @typedef {{ name: string, test: boolean, type: boolean }} Definition */

/** A step of the code that leads from a use to what it uses; `weak` says how far its type is only a guess. @typedef {{ words: string, name: string | null, spot: Spot, weak: string | null }} Step */

/** One thing that a use rests on. `kind` is the server's name for it. @typedef {{ kind: string, by: string | null, steps: readonly Step[] }} Ground */

/**
 * That one definition uses another. `side` says whether it did so before the change or does after it, and
 * `distance` how many uses lead from what changed to this one, itself counted.
 * @typedef {object} Use
 * @property {number} from
 * @property {number} to
 * @property {'before' | 'after'} side
 * @property {boolean} broken whether it led to a definition before the change and leads to none after it
 * @property {string} relation the server's name for it
 * @property {string} words the same for a person
 * @property {string} confidence
 * @property {number} distance
 * @property {Spot} spot
 * @property {readonly Ground[]} grounds
 */

/** A test of a definition; `seen` says whether a report saw it run that. @typedef {{ of: number, name: string | null, seen: boolean, results: readonly string[], spot: Spot | null }} Test */

/**
 * @typedef {object} Change
 * @property {string} words what the change is
 * @property {string | null} name the definition; `null` for a change of something else
 * @property {string | null} before the name it had, when that was another one
 * @property {Spot | null} spot
 * @property {string | null} detail
 * @property {readonly number[]} definitions what the uses of it lead to, before the change and after it
 */

/** Something the graph could not look into. @typedef {{ words: string, detail: string | null, spot: Spot | null }} Gap */

/**
 * Another live item whose branch meets this one. `more` counts the places that are not told.
 * @typedef {{ item: Named, branch: string, repository: string | null, shared: readonly { ground: string, path: string }[], more: number }} Other
 */

/**
 * @typedef {object} Compared
 * @property {'compared'} state
 * @property {string} revision
 * @property {string} base
 * @property {readonly string[]} repositories those that were looked at, that of the branch first
 * @property {readonly Change[]} changes
 * @property {readonly Definition[]} definitions
 * @property {readonly Use[]} uses
 * @property {readonly Test[]} tests
 * @property {readonly Gap[]} gaps
 * @property {number} gapsLeftOut
 * @property {string | null} stopped the limit that ended the answer
 * @property {boolean} goesOn whether there is more than this
 * @property {boolean} restricted whether something of the project is closed to the viewer
 * @property {{ items: readonly Other[], leftOut: number, notCompared: number }} others
 */

/**
 * What is known of a branch: nothing is published of it; it is published and the revision it left its base
 * at is not; a limit ended the question before there was an answer; or it was compared.
 * @typedef {{ state: 'unpublished', command: string }
 *   | { state: 'no_base', revision: string, base: string | null, command: string | null }
 *   | { state: 'stopped', revision: string, limit: string }
 *   | Compared} Told
 */

/** A published revision of a branch. @typedef {{ revision: string, base: string | null, current: boolean }} Revision */

/** @typedef {{ repository: string, branch: Named, revisions: readonly Revision[], told: Told }} BranchImpact */

/**
 * What the server answers of an item: `none` where there is no code to look into, otherwise a part for each
 * branch, with the revisions that were asked for and are not published any more.
 * @typedef {{ state: 'none' } | { state: 'told', gone: readonly string[], branches: readonly BranchImpact[] }} Impact
 */

/** @type {Parse<Spot>} */
const spot = (value, path) => {
  const raw = record(value, path);
  return {
    repository: nullable(text)(raw.repository, `${path}.repository`),
    path: text(raw.path, `${path}.path`),
    line: nullable(count)(raw.line, `${path}.line`),
    link: nullable(link)(raw.link, `${path}.link`),
  };
};

/** @type {Parse<Definition>} */
const definition = (value, path) => {
  const raw = record(value, path);
  return { name: text(raw.name, `${path}.name`), test: flag(raw.test, `${path}.test`), type: flag(raw.type, `${path}.type`) };
};

/** @type {Parse<Step>} */
const step = (value, path) => {
  const raw = record(value, path);
  return {
    words: text(raw.words, `${path}.words`),
    name: nullable(text)(raw.name, `${path}.name`),
    spot: spot(raw.spot, `${path}.spot`),
    weak: nullable(text)(raw.weak, `${path}.weak`),
  };
};

/** @type {Parse<Ground>} */
const ground = (value, path) => {
  const raw = record(value, path);
  return {
    kind: text(raw.kind, `${path}.kind`),
    by: nullable(text)(raw.by, `${path}.by`),
    steps: nullable(list(step))(raw.steps, `${path}.steps`) ?? [],
  };
};

/** Parses the number of one of `definitions`. @param {readonly Definition[]} definitions @returns {Parse<number>} */
const among = (definitions) => (value, path) => {
  const at = count(value, path);
  if (at >= definitions.length) {
    throw new ContractError(path, 'the number of a definition');
  }
  return at;
};

/** @param {Parse<number>} known @returns {Parse<Use>} */
const use = (known) => (value, path) => {
  const raw = record(value, path);
  return {
    from: known(raw.from, `${path}.from`),
    to: known(raw.to, `${path}.to`),
    side: oneOf(/** @type {const} */ (['before', 'after']))(raw.side, `${path}.side`),
    broken: flag(raw.broken, `${path}.broken`),
    relation: text(raw.relation, `${path}.relation`),
    words: text(raw.words, `${path}.words`),
    confidence: text(raw.confidence, `${path}.confidence`),
    distance: count(raw.distance, `${path}.distance`),
    spot: spot(raw.spot, `${path}.spot`),
    grounds: list(ground)(raw.grounds, `${path}.grounds`),
  };
};

/** @param {Parse<number>} known @returns {Parse<Test>} */
const testOf = (known) => (value, path) => {
  const raw = record(value, path);
  return {
    of: known(raw.of, `${path}.of`),
    name: nullable(text)(raw.name, `${path}.name`),
    seen: flag(raw.seen, `${path}.seen`),
    results: list(text)(raw.results, `${path}.results`),
    spot: nullable(spot)(raw.spot, `${path}.spot`),
  };
};

/** @param {Parse<number>} known @returns {Parse<Change>} */
const change = (known) => (value, path) => {
  const raw = record(value, path);
  return {
    words: text(raw.words, `${path}.words`),
    name: nullable(text)(raw.name, `${path}.name`),
    before: nullable(text)(raw.before, `${path}.before`),
    spot: nullable(spot)(raw.spot, `${path}.spot`),
    detail: nullable(text)(raw.detail, `${path}.detail`),
    definitions: list(known)(raw.definitions, `${path}.definitions`),
  };
};

/** @type {Parse<Gap>} */
const gap = (value, path) => {
  const raw = record(value, path);
  return {
    words: text(raw.words, `${path}.words`),
    detail: nullable(text)(raw.detail, `${path}.detail`),
    spot: nullable(spot)(raw.spot, `${path}.spot`),
  };
};

/** @type {Parse<Other['shared'][number]>} */
const sharedPlace = (value, path) => {
  const raw = record(value, path);
  return { ground: text(raw.ground, `${path}.ground`), path: text(raw.path, `${path}.path`) };
};

/** @type {Parse<Other>} */
const other = (value, path) => {
  const raw = record(value, path);
  return {
    item: ticket(raw.item, `${path}.item`),
    branch: text(raw.branch, `${path}.branch`),
    repository: nullable(text)(raw.repository, `${path}.repository`),
    shared: list(sharedPlace)(raw.shared, `${path}.shared`),
    more: count(raw.more, `${path}.more`),
  };
};

/** @type {Parse<Compared>} */
const compared = (value, path) => {
  const raw = record(value, path);
  const definitions = list(definition)(raw.definitions, `${path}.definitions`);
  const known = among(definitions);
  const others = record(raw.others, `${path}.others`);
  return {
    state: 'compared',
    revision: text(raw.revision, `${path}.revision`),
    base: text(raw.base, `${path}.base`),
    repositories: list(text)(raw.repositories, `${path}.repositories`),
    definitions,
    changes: list(change(known))(raw.changes, `${path}.changes`),
    uses: list(use(known))(raw.uses, `${path}.uses`),
    tests: list(testOf(known))(raw.tests, `${path}.tests`),
    gaps: list(gap)(raw.gaps, `${path}.gaps`),
    gapsLeftOut: count(raw.gaps_left_out, `${path}.gaps_left_out`),
    stopped: nullable(text)(raw.stopped, `${path}.stopped`),
    goesOn: flag(raw.goes_on, `${path}.goes_on`),
    restricted: flag(raw.restricted, `${path}.restricted`),
    others: {
      items: list(other)(others.items, `${path}.others.items`),
      leftOut: count(others.left_out, `${path}.others.left_out`),
      notCompared: count(others.not_compared, `${path}.others.not_compared`),
    },
  };
};

/** @type {Parse<Told>} */
const told = oneWay(/** @type {Readonly<Record<string, Parse<Told>>>} */ ({
  unpublished: (value, path) => ({ state: 'unpublished', command: text(record(value, path).command, `${path}.command`) }),
  no_base: (value, path) => {
    const raw = record(value, path);
    return {
      state: 'no_base',
      revision: text(raw.revision, `${path}.revision`),
      base: nullable(text)(raw.base, `${path}.base`),
      command: nullable(text)(raw.command, `${path}.command`),
    };
  },
  stopped: (value, path) => {
    const raw = record(value, path);
    return { state: 'stopped', revision: text(raw.revision, `${path}.revision`), limit: text(raw.limit, `${path}.limit`) };
  },
  compared,
}));

/** @type {Parse<Revision>} */
const revision = (value, path) => {
  const raw = record(value, path);
  return {
    revision: text(raw.revision, `${path}.revision`),
    base: nullable(text)(raw.base, `${path}.base`),
    current: flag(raw.current, `${path}.current`),
  };
};

/** @type {Parse<BranchImpact>} */
const branchImpact = (value, path) => {
  const raw = record(value, path);
  return {
    repository: text(raw.repository, `${path}.repository`),
    branch: branch(raw.branch, `${path}.branch`),
    revisions: list(revision)(raw.revisions, `${path}.revisions`),
    told: told(raw.told, `${path}.told`),
  };
};

/** @type {Parse<Impact>} */
const impact = oneWay(/** @type {Readonly<Record<string, Parse<Impact>>>} */ ({
  none: () => ({ state: 'none' }),
  told: (value, path) => {
    const raw = record(value, path);
    return {
      state: 'told',
      gone: list(text)(raw.gone, `${path}.gone`),
      branches: list(branchImpact)(raw.branches, `${path}.branches`),
    };
  },
}));

/** @param {unknown} body @returns {Impact} */
export const parseImpact = (body) => impact(body, 'impact');

/** Whether a use is proven. What the page does not know is not. @param {Pick<Use, 'confidence'>} use */
export const isProven = ({ confidence }) => confidence === 'proven';

/** Whether nothing was left out, so that an empty list means that there is nothing. @param {Compared} told */
export const isWhole = ({ gaps, gapsLeftOut, stopped, goesOn, restricted }) => gaps.length === 0 && gapsLeftOut === 0
  && stopped === null && !goesOn && !restricted;

/**
 * In which state the uses are shown that stand in the repository of the branch: `mixed` when some stand
 * where they did before the change and some where they do after it. Another repository has one state only.
 * @param {Compared} told
 * @returns {'before' | 'after' | 'mixed'}
 */
export function sideOf({ uses }) {
  const sides = new Set(uses.filter(({ spot: { repository } }) => repository === null).map(({ side }) => side));
  if (sides.size > 1) {
    return 'mixed';
  }
  return sides.has('before') ? 'before' : 'after';
}

/**
 * A use with the number of the definition that it leads to, on its way from what changed, and the names of
 * those between the two, the nearest to it first.
 * @typedef {{ use: Use, who: number, through: readonly string[] }} Reached
 */

/** One change with its uses and its tests; `change` is `null` for those that lead to none of the changes told. @typedef {{ change: Change | null, proven: readonly Reached[], possible: readonly Reached[], tests: readonly Test[] }} Group */

/** @param {Change | null} change @param {readonly Reached[]} reached @param {readonly Test[]} tests @returns {Group} */
const group = (change, reached, tests) => ({
  change,
  proven: reached.filter(({ use }) => isProven(use)),
  possible: reached.filter(({ use }) => !isProven(use)),
  tests,
});

/**
 * Every use that leads to one of `starts`, over as many definitions as it takes. The way goes from what is
 * used to who uses it, and from what fulfils a contract to the contract, whose users may run it. It ends at
 * a type for what the type holds or fulfils: who uses the type does not use all of that.
 * @param {Compared} told
 * @param {readonly number[]} starts
 * @returns {Reached[]}
 */
function reachedFrom({ definitions, uses }, starts) {
  /** @type {Map<Use, Reached>} */
  const found = new Map();
  const seen = new Set(starts);
  /** @type {{ at: number, through: readonly string[] }[]} */
  const ways = starts.map((at) => ({ at, through: [] }));
  for (const { at, through } of ways) {
    for (const use of uses) {
      const isContract = use.from === at && use.relation === 'implements';
      if ((use.to === at || isContract) && !found.has(use)) {
        const who = use.to === at ? use.from : use.to;
        found.set(use, { use, who, through });
        if (use.relation !== 'defines' && !(isContract && definitions[at]?.type === true) && !seen.has(who)) {
          seen.add(who);
          ways.push({ at: who, through: [definitions[who]?.name ?? '', ...through] });
        }
      }
    }
  }
  return uses.flatMap((use) => found.get(use) ?? []);
}

/**
 * What changed, each with its uses and its tests. A use that leads to several changes stands under each of
 * them. Uses and tests that lead to none of the changes told stand in a last group.
 * @param {Compared} told
 * @returns {Group[]}
 */
export function groupsOf(told) {
  const { changes, uses, tests } = told;
  const groups = changes.map((change) => group(
    change,
    reachedFrom(told, change.definitions),
    tests.filter(({ of }) => change.definitions.includes(of)),
  ));
  const placed = new Set(groups.flatMap(({ proven, possible }) => [...proven, ...possible].map(({ use }) => use)));
  const apart = uses.filter((use) => !placed.has(use)).map((use) => ({ use, who: use.from, through: [] }));
  const testsApart = tests.filter(({ of }) => !changes.some(({ definitions }) => definitions.includes(of)));
  return apart.length + testsApart.length === 0 ? groups : [...groups, group(null, apart, testsApart)];
}

/** The revision of a branch that the answer is about; `null` when nothing is published of it. @param {BranchImpact} branch */
export const shownRevision = ({ told }) => (told.state === 'unpublished' ? null : told.revision);

/**
 * The revisions to ask for once `chosen` was chosen for one branch. What is shown of the others stays; one
 * whose newest revision is shown is not asked for, so that a newer one is shown once it is published.
 * @param {readonly BranchImpact[]} branches
 * @param {BranchImpact} of
 * @param {string} chosen
 * @returns {string[]}
 */
export const choosing = (branches, of, chosen) => branches.flatMap((one) => {
  const shown = one === of ? chosen : shownRevision(one);
  const isNewest = one.revisions.some(({ current, revision: published }) => current && published === shown);
  return shown === null || isNewest ? [] : [shown];
});
