// @ts-check
/** What a person asks of what is read of the run in the window of its item. */

/** @param {ReturnType<typeof import('./kanban-run-reads.js').createRunReads>} run */
export const runWays = (run) => ({
  /** Reads the steps that come before the first one shown. */
  readOlderSteps() {
    run.feed()?.readOlder();
  },

  /** Reads the steps that came since the last one shown, at once. */
  readNewSteps() {
    run.feed()?.news();
  },

  /** Reads once more what the run in the window changed. */
  readChanges() {
    run.changesAgain();
  },

  /** Reads once more what the reviewers of the run in the window said. */
  readReviewers() {
    run.reviewersAgain();
  },

  /** Reads what was printed before what is shown of an output. */
  readOlderOutput() {
    run.olderOutput();
  },

  /** The person reads above the end of what is shown of an output, or is at it again. @param {boolean} above */
  readsAbove(above) {
    run.readsAbove(above);
  },

  /** The person chose another editor, or none. */
  editorChosen() {
    run.watch();
  },

  /** The person looks at where the work of the run in the window is from now on, or no more. @param {boolean} looks */
  looksAtFiles(looks) {
    run.looksAtFiles(looks);
  },

  /** Has the machine of the run in the window tell once more where its work is. */
  findTrees() {
    run.trees()?.look();
  },

  /** Has the work of the run in the window opened in a tree for the viewer. */
  openTree() {
    run.trees()?.open();
  },

  /** Has the tree removed that was opened for the viewer. */
  closeTree() {
    run.trees()?.close();
  },
});
