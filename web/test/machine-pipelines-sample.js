// @ts-check
/** What a machine says of its pipelines, as it writes it, for the tests of what the page makes of it. */

/** A step as it is told. @param {string} name @param {string} does @param {object} [over] */
export const step = (name, does, over = {}) => ({ name, does, ...over });

/** An answer that parts a bug from a question, whose work only a bug comes to. */
export const TRIAGE = Object.freeze([
  step('triage', 'answer', { instructions: 'Is it a bug?', outcomes: ['bug', 'question'] }),
  step('fix', 'work', { when: { triage: ['bug'] } }),
  step('checks', 'checks', { when: { triage: ['bug'] } }),
]);

/** What a text means where a run can follow it. @param {readonly object[]} [steps] */
export const fits = (steps = TRIAGE) => ({
  fits: {
    title: 'A bug, or a question',
    steps,
    ways: [
      { outcomes: { triage: 'bug' }, steps: ['triage', 'fix', 'checks'], ends: 'pull_request' },
      { outcomes: { triage: 'question' }, steps: ['triage'], ends: 'answer' },
    ],
  },
});

/** A description as it stands. @param {object} [over] */
export const described = (over = {}) => ({
  name: 'triage',
  text: '# Ours\ntitle = "A bug, or a question"\n',
  reads: fits(),
  digest: 'a'.repeat(64),
  can_change: true,
  versions: [{ number: 1, since: '2026-12-30T09:15:00Z' }],
  made: [],
  ...over,
});

/** How it stands where nothing describes it. @param {string} name */
export const nowhere = (name) => described({ name, text: '', reads: { unfit: 'it has no title' }, digest: null, versions: [] });

/** What a draft would be. @param {object} [over] */
export const lookedAt = (over = {}) => ({
  text: '# Ours\ntitle = "Another"\n',
  reads: fits(),
  tried: { steps: TRIAGE.map(({ name }, at) => (at === 0 ? { name, passage: 'taken' } : { name, passage: 'not_known', because: { step: 'triage' } })) },
  changes: [{ from_line: 1, to_line: 1, lines: [{ fate: 'kept', text: '# Ours' }, { fate: 'removed', text: 'title = "A bug, or a question"' }, { fate: 'added', text: 'title = "Another"' }] }],
  ...over,
});

/** Which pipelines there are. */
export const LISTED = Object.freeze({
  listed: {
    pipelines: [
      { name: 'feature', title: 'Work, the required checks and a review', has_file: false, can_change: false },
      { name: 'triage', title: 'A bug, or a question', has_file: true, can_change: true },
      { name: 'broken', unfit: 'it has no steps', has_file: true, can_change: true },
    ],
    made: [],
  },
});
