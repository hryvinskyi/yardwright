// @ts-check
/**
 * Choosing what a reviewer found for the agent: a box to tick beside each finding, and once one is
 * ticked, the way to put them into the form of the person, where nothing goes before they send it.
 */

import { filledWith } from './kanban-filled.js';
import { findingKey, findingsOutlook, textOfFindings } from './kanban-findings.js';
import { h, useLayoutEffect, useState } from './preact.js';
import { tr, trCount, trWith } from './translate.js';

/** @typedef {import('./kanban-findings.js').Picked} Picked */

/**
 * The findings of a run as they are chosen.
 * @typedef {object} Picks
 * @property {readonly Picked[]} all
 * @property {(at: Pick<Picked, 'seq' | 'place'>) => boolean} has
 * @property {(one: Picked) => void} turn ticks a finding, or takes the tick away
 * @property {() => void} clear
 */

/**
 * The findings that are ticked, for as long as any can be.
 * @param {boolean} canPick
 * @returns {Picks}
 */
export function usePicks(canPick) {
  const [all, setAll] = useState(/** @type {readonly Picked[]} */ ([]));
  /** @param {Pick<Picked, 'seq' | 'place'>} at */
  const has = (at) => all.some((one) => findingKey(one) === findingKey(at));
  const clear = () => setAll([]);
  useLayoutEffect(() => {
    if (!canPick) {
      clear();
    }
  }, [canPick]);
  return {
    all,
    has,
    turn: (one) => setAll(has(one) ? all.filter((other) => findingKey(other) !== findingKey(one)) : [...all, one]),
    clear,
  };
}

/** The box beside a finding. @param {{ one: Picked, picks: Picks, describedBy: string }} props */
export const FindingTick = ({ one, picks, describedBy }) => h('label', { class: 'check found__tick' }, h('input', {
  type: 'checkbox',
  checked: picks.has(one),
  'aria-label': tr('{path}, line {line}', { path: one.finding.path, line: one.finding.line }),
  'aria-describedby': describedBy,
  onInput: () => picks.turn(one),
}));

/**
 * The findings that are ticked, and the way into the form for them.
 * @param {{
 *   kanban: import('./kanban-store.js').Kanban,
 *   item: number,
 *   run: string,
 *   words: import('./kanban-steps.js').WaitingWords | null,
 *   picks: Picks,
 *   hand: (findings: string) => void,
 * }} props `hand` puts their text into the form
 */
export function FindingsBar({ kanban, item, run, words, picks, hand }) {
  if (picks.all.length === 0) {
    return null;
  }
  const { why } = findingsOutlook({ words, typed: filledWith(kanban.draft('tell', item, run)), picked: picks.all });
  const { sending } = kanban.progress('tell', item, run);
  return h(
    'div',
    { class: 'remark-bar', role: 'group', 'aria-label': tr('Findings for the agent') },
    h('p', {}, trWith('{findings} ticked.', { findings: h('b', {}, trCount('1 finding', '{count} findings', picks.all.length)) }), ' ', h('button', { type: 'button', class: 'mini', onClick: picks.clear }, tr('Untick'))),
    h('div', { role: 'alert' }, why === '' ? null : h('p', {}, why)),
    h('button', {
      type: 'button',
      class: 'btn btn--pri',
      disabled: sending || why !== '',
      onClick: () => {
        hand(textOfFindings(picks.all));
        picks.clear();
      },
    }, tr('Send to the agent…')),
  );
}
