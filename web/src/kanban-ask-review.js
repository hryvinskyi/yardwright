// @ts-check
/**
 * The form in which a person asks another agent to look at a pull request that waits for them: whose
 * reviewer looks, at what, and what the run has left for it.
 */

import { ChoiceRows } from './kanban-choice-rows.js';
import { filledWith } from './kanban-filled.js';
import { Field, Stops } from './kanban-form-parts.js';
import { firstReviewer, reviewerChoices, reviewerStops, titleOf } from './kanban-pairs.js';
import { LOOK_AT, REVIEWER } from './kanban-review-request.js';
import { runAsk } from './kanban-run-ask.js';
import { RunWays } from './kanban-run-forms.js';
import { leftWords } from './kanban-spending.js';
import { checkoutOf } from './kanban-tell-wish.js';
import { LONGEST } from './kanban-words.js';
import { h, useState } from './preact.js';
import { tr, trWith } from './translate.js';

/** The profile that was chosen in a form before; `undefined` when none was. @param {import('./kanban-filled.js').Entries} draft */
function chosenBefore(draft) {
  const [profile] = filledWith(draft).all(REVIEWER);
  return profile === undefined ? undefined : profile || null;
}

/**
 * The fields of the form. The reviewer that the person did not choose is the one that can look now.
 * @param {import('./kanban-dialog.js').BodyProps} props
 * @returns {import('./kanban-dialog.js').Fields}
 */
export function useAskReview({ card, item, pick, control, draft }) {
  const [begun] = useState(() => (draft.length === 0 ? LOOK_AT : filledWith(draft).text('text')));
  const [picked, choose] = useState(() => chosenBefore(draft));
  const run = item?.runs.find((one) => one.run === pick) ?? null;
  const { host, stops: inTheWay, ways } = runAsk('resume', card, pick, control);
  const checkout = checkoutOf({ run: { machine: run?.machine ?? null }, control, areas: item?.areas.map(({ full }) => full) ?? [] });
  const agents = checkout?.agents ?? [];
  const profile = picked === undefined ? firstReviewer(agents) : picked;
  const stops = inTheWay ?? (checkout === null ? null : reviewerStops(checkout, profile));
  const left = run === null || run.spending === null ? null : leftWords(run.spending);
  return {
    stops,
    fields: [
      h('p', { class: 'dim' }, tr('The reviewer changes nothing and sends nobody anything. You decide what of it goes to the agent.')),
      agents.length === 0 ? null : h(ChoiceRows, {
        legend: tr('Who looks'),
        name: REVIEWER,
        rows: reviewerChoices(agents).map(({ profile: of, says, out }) => ({
          value: of ?? '',
          title: titleOf(of),
          says,
          out: out && of !== profile,
          on: of === profile,
          choose: () => choose(of),
        })),
      }),
      h(Field, {
        id: 'kb-look-at',
        label: tr('What to look at'),
        hint: tr('Leave it empty to have the whole pull request looked at.'),
        children: h('textarea', {
          class: 'textarea',
          id: 'kb-look-at',
          name: 'text',
          rows: 3,
          maxLength: LONGEST,
          defaultValue: begun,
          'data-sends': true,
          'aria-describedby': 'kb-look-at-hint',
        }),
      }),
      h('input', { type: 'hidden', name: 'run', value: pick }),
      h('p', { class: 'hint' }, host === null ? null : [trWith('Its machine is {host}.', { host: h('b', {}, host) }), ' '], left),
      h(Stops, { why: stops }),
      h(RunWays, { ways }),
    ],
  };
}
