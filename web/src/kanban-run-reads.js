// @ts-check
/**
 * Reading what the window of an item shows of a run of the viewer: its steps, and, while they look at
 * that, what the run changed with what its reviewers said, and what its machine tells of it. Of a run whose
 * story they remark on beside the item, what the remarks need: the words that wait for its agent, and the
 * commit it is at.
 */

import { NOTHING_READ, openLatest } from './kanban-changes-feed.js';
import { openFeed } from './kanban-feed.js';
import { machineAsker } from './kanban-machine.js';
import { NOTHING_HEARD, openOutputs } from './kanban-output-feed.js';
import { whoseSteps } from './kanban-run-sessions.js';
import { isAtWork } from './kanban-runs.js';
import { newestTold } from './kanban-story.js';
import { NOT_ASKED, openTrees } from './kanban-tree-feed.js';

/** What the reads fill in. @typedef {Pick<import('./kanban-state.js').KanbanState, 'feed' | 'changes' | 'reviewers' | 'outputs' | 'trees'>} Shown */

/**
 * @template H
 * @typedef {object} RunReadsDeps
 * @property {Pick<import('./kanban-gateway.js').KanbanGateway, 'steps' | 'changes' | 'reviewers' | 'send' | 'answer'>} read
 * @property {import('./coalesce.js').Timer<H>} timer
 * @property {() => boolean} hidden whether nobody can see the page
 * @property {(machine: string | null) => boolean} opensFiles whether the person opens the files on a machine of
 *   that id in an editor from here
 * @property {() => import('./kanban-state.js').KanbanState['opened']} opened what the window shows
 * @property {(run: string) => boolean} isRemarkedOn whether the person remarks on the story of a run
 * @property {(run: string, commit: string) => void} onCommit told the last commit that a run told of, as long
 *   as what it changed is read
 * @property {(change: Partial<Shown>) => void} set
 * @property {() => void} onSignedOut
 */

/**
 * @template H
 * @param {RunReadsDeps<H>} deps
 */
export function createRunReads({ read, timer, hidden, opensFiles, opened, isRemarkedOn, onCommit, set, onSignedOut }) {
  /** @type {import('./kanban-feed.js').Feed | null} */
  let feed = null;
  /** What the run changed and what its reviewers said. @type {{ changes: import('./kanban-changes-feed.js').LatestFeed<import('./kanban-changes.js').Changes>, reviewers: import('./kanban-changes-feed.js').LatestFeed } | null} */
  let looked = null;
  let looking = false;
  /** What the machine of the run tells: what its programs printed, and where its work is. @type {{ outputs: ReturnType<typeof openOutputs>, trees: ReturnType<typeof openTrees>, state: string, opensFiles: boolean, looksAtFiles: boolean } | null} */
  let machine = null;
  const ask = machineAsker({ gateway: read, timer, hidden });
  /**
   * The run whose story is remarked on. It is read for as long as its person stays with the item and no later
   * run tells a story there.
   * @type {string | null}
   */
  let remarked = null;

  /** The run to read, as a part of the window. @returns {Pick<import('./kanban-paths.js').RunPart, 'run' | 'session' | 'helper'> | null} */
  const partToRead = () => {
    const window = opened();
    if (window === null || window.part !== null) {
      remarked = null;
      return window?.part ?? null;
    }
    const told = newestTold(window.item?.runs ?? []);
    remarked = told?.mine === true && (told.run === remarked || isRemarkedOn(told.run)) ? told.run : null;
    return remarked === null ? null : { run: remarked, helper: null };
  };

  const watchSteps = () => {
    const window = opened();
    const part = partToRead();
    const own = window?.item?.runs.find(({ run, mine }) => mine && run === part?.run);
    const whose = own === undefined || part === null ? null : whoseSteps(own, part);
    if (feed?.whose.run === whose?.run && feed?.whose.session === whose?.session && feed?.whose.helper === whose?.helper) {
      return;
    }
    feed?.stop();
    feed = null;
    if (whose !== null) {
      const opening = openFeed({
        read: read.steps,
        timer,
        hidden,
        onChange: () => {
          set({ feed: opening.state() });
          watchChanges();
        },
        onSignedOut,
      }, whose);
      feed = opening;
    }
    set({ feed: feed?.state() ?? null });
  };

  const tellCommit = () => {
    const head = looked?.changes.state().value?.head ?? null;
    if (looked !== null && head !== null) {
      onCommit(looked.changes.run, head);
    }
  };

  const leaveChanges = () => {
    looked?.changes.stop();
    looked?.reviewers.stop();
  };

  /**
   * Reads what the run in the window changed while it is looked at or its story is remarked on, as often as
   * its steps say it was told. What reviewers say is read at each look as well: they write while the run
   * waits and tells nothing.
   */
  const watchChanges = () => {
    const run = feed?.whose.run ?? null;
    if (looked !== null && looked.changes.run !== run) {
      leaveChanges();
      looked = null;
      set({ changes: NOTHING_READ, reviewers: NOTHING_READ });
    }
    const told = feed?.state().changed ?? null;
    const wasLooking = looking;
    looking = run !== null && told !== null && opened()?.part?.shows === 'changes';
    if (run === null || told === null || !(looking || remarked !== null)) {
      return;
    }
    looked ??= {
      changes: openLatest({
        read: read.changes,
        onChange: (now) => {
          set({ changes: now });
          tellCommit();
        },
        onSignedOut,
      }, run),
      reviewers: openLatest({ read: read.reviewers, onChange: (now) => set({ reviewers: now }), onSignedOut }, run),
    };
    looked.changes.follow(told);
    if (looking) {
      looked.reviewers.follow(told, !wasLooking);
    }
    tellCommit();
  };

  const leaveMachine = () => {
    machine?.outputs.stop();
    machine?.trees.stop();
  };

  /**
   * Has the machine of the run in the window tell what its programs printed while that is looked at, and
   * where its work is while somebody looks at that, or at what it changed and opens files. That was told as
   * the run stood then, so it is asked again once the run moved on.
   */
  const watchMachine = () => {
    const window = opened();
    const part = window?.part ?? null;
    const run = window?.item?.runs.find((one) => one.run === feed?.whose.run) ?? null;
    if (machine !== null && machine.outputs.run !== run?.run) {
      leaveMachine();
      machine = null;
      set({ outputs: NOTHING_HEARD, trees: NOT_ASKED });
    }
    if (run === null) {
      return;
    }
    const deps = { ask, timer, hidden, onSignedOut };
    machine ??= {
      outputs: openOutputs({ ...deps, onChange: (outputs) => set({ outputs }) }, run.run),
      trees: openTrees({ ...deps, onChange: (trees) => set({ trees }) }, run.run),
      state: run.standing.state,
      opensFiles: false,
      looksAtFiles: false,
    };
    const hasMoved = machine.state !== run.standing.state;
    machine.state = run.standing.state;
    const opens = part?.shows === 'changes' && opensFiles(run.machine?.id ?? null);
    const comes = opens && !machine.opensFiles;
    machine.opensFiles = opens;
    if (comes) {
      machine.trees.look();
    } else if (!opens && !machine.looksAtFiles) {
      machine.trees.stop();
    } else if (hasMoved) {
      machine.trees.again();
    }
    if (part?.shows === 'output') {
      machine.outputs.show(part.output ?? null, isAtWork(run.standing));
    } else {
      machine.outputs.stop();
    }
  };

  return {
    /** Reads what the window shows of a run, once the item says that the run is the viewer's. */
    watch() {
      watchSteps();
      watchChanges();
      watchMachine();
    },

    /** The steps that are read, if any are. */
    feed: () => feed,

    /** Reads once more what the run changed. */
    changesAgain() {
      looked?.changes.again();
    },

    /** Reads once more what the reviewers of the run said. */
    reviewersAgain() {
      looked?.reviewers.again();
    },

    /** Reads what was printed before what is shown of an output. */
    olderOutput() {
      machine?.outputs.older();
    },

    /** A person reads above the end of what is shown of an output, or is at it again. @param {boolean} above */
    readsAbove(above) {
      machine?.outputs.readsAbove(above);
    },

    /** What the machine of the run is asked of its trees; `null` while no run of the viewer is in the window. */
    trees: () => machine?.trees ?? null,

    /** Somebody looks at where the work is from now on, or no more. @param {boolean} looks */
    looksAtFiles(looks) {
      if (machine !== null && machine.looksAtFiles !== looks) {
        machine.looksAtFiles = looks;
        if (looks) {
          machine.trees.look();
        } else if (!machine.opensFiles) {
          machine.trees.stop();
        }
      }
    },

    /** Stops every read under way. */
    stop() {
      feed?.stop();
      leaveChanges();
      leaveMachine();
    },
  };
}
