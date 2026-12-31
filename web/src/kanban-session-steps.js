// @ts-check
/**
 * What the agent of a run or a helper of it did: what of its steps to show, the steps themselves with the
 * newest at the end, and what it does now. New steps never move what a person reads: the view goes along
 * with them only while its end is in sight, and says that there are more below otherwise.
 */

import { runningText } from './amount-text.js';
import { placesAt } from './kanban-back.js';
import { takesCommandsOf } from './kanban-control.js';
import { helperStateOf } from './kanban-crew.js';
import { doingWords } from './kanban-doing.js';
import { doingNow, entriesOf } from './kanban-entries.js';
import { groupSizes, isNarrowed, ownWordsOf, seenOf } from './kanban-entry-filter.js';
import { EntryView } from './kanban-entry-view.js';
import { placeOfRunPicked } from './kanban-filled.js';
import { Icon } from './kanban-parts.js';
import { pathOf, wordPicturePath } from './kanban-paths.js';
import { useReadingPlace } from './kanban-reading-place.js';
import { RunWhy } from './kanban-run-view.js';
import { isAtWork } from './kanban-runs.js';
import { marksOver, setAsideOf } from './kanban-set-aside.js';
import { placeNamed } from './kanban-turns.js';
import { AsideMark } from './kanban-went-back-view.js';
import { h, useEffect, useMemo, useRef, useState } from './preact.js';
import { tr, trCount, trWith } from './translate.js';

/** @typedef {import('./kanban-entry-filter.js').Group} Group */
/** @typedef {import('./kanban-entries.js').Entry} Entry */
/** @typedef {import('./kanban-feed.js').FeedState} FeedState */
/** @typedef {import('./kanban-paths.js').RunPart} RunPart */
/** @typedef {import('./kanban-item.js').Run} Run */
/** @typedef {import('./kanban-store.js').Kanban} Kanban */

/** How near the first step older ones are asked for, in pixels. */
const NEAR_START = 400;

/** Where a person changes the commands of their machines. @type {import('./kanban-references.js').Link} */
const COMMANDS = Object.freeze({ href: '/ui/settings#settings-machines', outside: false });

/** The turns of a helper. @type {Run['turns']} */
const NO_TURNS = Object.freeze([]);

/** How often the running clock is worded again, in milliseconds. */
const TICK_MS = 1000;

/** The groups to choose from, in their order. @type {readonly { group: Group, name: string }[]} */
const GROUPS = Object.freeze([
  { group: 'all', name: tr('Everything') },
  { group: 'messages', name: tr('Messages') },
  { group: 'commands', name: tr('Commands') },
  { group: 'files', name: tr('Files') },
  { group: 'helpers', name: tr('Helpers') },
]);

/**
 * The ways between what the person themself said to the agent.
 * @param {{ own: readonly number[], older: boolean, at: number | null, go: (way: 'before' | 'after') => void }} props
 */
const OwnWords = ({ own, older, at, go }) => h(
  'div',
  { class: 'feedbar__own', role: 'group', 'aria-label': tr('What you said') },
  h(
    'span',
    { role: 'status' },
    trWith('You said {count}', {
      count: h('span', { class: 'k' }, at !== null && own.includes(at) && !older
        ? tr('{here} of {count}', { here: own.indexOf(at) + 1, count: own.length })
        : `${own.length}${older ? '+' : ''}`),
    }),
  ),
  h('button', { type: 'button', 'aria-label': tr('What you said before'), title: tr('What you said before'), onClick: () => go('before') }, h(Icon, { name: 'up' })),
  h('button', { type: 'button', 'aria-label': tr('What you said after'), title: tr('What you said after'), onClick: () => go('after') }, h(Icon, { name: 'down' })),
);

/**
 * What of the steps to show, and the ways between the person's own words among them.
 * @param {{
 *   sizes: ReadonlyMap<Group, number>,
 *   older: boolean,
 *   asked: import('./kanban-entry-filter.js').Asked,
 *   ask: (asked: import('./kanban-entry-filter.js').Asked) => void,
 *   own: readonly number[],
 *   at: number | null,
 *   go: (way: 'before' | 'after') => void,
 * }} props
 */
const FeedFilters = ({ sizes, older, asked, ask, own, at, go }) => h(
  'div',
  { class: 'feedbar' },
  h(
    'div',
    { class: 'feedbar__pick', role: 'group', 'aria-label': tr('Show') },
    GROUPS.filter(({ group }) => group === 'all' || group === asked.group || sizes.has(group)).map(({ group, name }) => h(
      'button',
      { key: group, type: 'button', 'aria-pressed': String(asked.group === group), onClick: () => ask({ ...asked, group }) },
      name,
      group === 'all' ? null : h('span', { class: 'k' }, `${sizes.get(group) ?? 0}${older ? '+' : ''}`),
    )),
  ),
  own.length === 0 ? null : h(OwnWords, { own, older, at, go }),
  h('input', {
    class: 'input feedbar__find',
    type: 'search',
    placeholder: tr('Find in the steps'),
    'aria-label': tr('Find in the steps'),
    value: asked.find,
    onInput: (/** @type {Event} */ { currentTarget }) => {
      if (currentTarget instanceof HTMLInputElement) {
        ask({ ...asked, find: currentTarget.value });
      }
    },
  }),
);

/**
 * What the agent does now and for how long, on a clock of its own.
 * @param {{ doing: NonNullable<ReturnType<typeof doingNow>>, live: boolean, clock: () => Date }} props
 */
function NowLine({ doing: { on, since }, live, clock }) {
  const [, tick] = useState(0);
  useEffect(() => {
    const ticking = setInterval(() => tick((turn) => turn + 1), TICK_MS);
    return () => clearInterval(ticking);
  }, []);
  const { words, literal } = doingWords(on);
  return h(
    'p',
    { class: `nowline${live ? '' : ' is-off'}` },
    h('i', { 'aria-hidden': 'true' }),
    h('b', {}, live ? tr('Now') : tr('Last seen')),
    h('span', { class: `nowline__what${literal ? ' mono' : ''}` }, words),
    h('span', { class: 'nowline__time mono', 'aria-hidden': 'true' }, runningText(clock().getTime() - since.getTime())),
  );
}

/** What is said in place of the steps when there are none. @param {{ kanban: Kanban, run: Run, part: RunPart, isHere: boolean, feed: FeedState }} props */
function NoSteps({ kanban, run, part, isHere, feed }) {
  if (feed.status === 'reading') {
    return h('p', { class: 'dim', role: 'status' }, tr('Reading the steps…'));
  }
  if (feed.status === 'failed') {
    return h('div', { class: 'acts' }, h('p', {}, tr('The steps could not be read.')), h('button', { type: 'button', class: 'btn', onClick: kanban.readNewSteps }, tr('Read them again')));
  }
  if (feed.removed) {
    return h('p', { class: 'dim' }, tr('The steps of this run are no longer on this server.'));
  }
  if (feed.status === 'missing') {
    return h('p', { class: 'dim' }, tr('The server has no such run of yours.'));
  }
  if (part.helper !== null) {
    return h('p', { class: 'dim' }, tr('Nothing is known of this helper.'));
  }
  if (!isHere) {
    return h('p', { class: 'dim' }, tr('Its machine sent no steps of this session.'));
  }
  return h('p', { class: 'dim' }, isAtWork(run.standing) ? tr('Nothing is written down yet. The first steps show up here by themselves.') : tr('Its machine sent no steps of this run.'));
}

/**
 * The entries `steps` make, made again only when the steps are others.
 * @param {FeedState['steps']} steps
 * @param {string | null} helper
 */
function useEntries(steps, helper) {
  const made = useRef(/** @type {{ of: FeedState['steps'], entries: readonly Entry[] } | null} */ (null));
  if (made.current?.of !== steps) {
    made.current = { of: steps, entries: entriesOf(steps, helper) };
  }
  return made.current.entries;
}

/**
 * The steps, what of them to show, and what the agent does now.
 * @param {{
 *   kanban: Kanban,
 *   item: number,
 *   run: Run,
 *   part: RunPart,
 *   feed: FeedState,
 *   control: import('./kanban-control.js').Known,
 *   live: boolean,
 *   working: boolean,
 *   isHere: boolean,
 *   picks: import('./kanban-findings-view.js').Picks | null,
 *   askReview: (() => void) | null,
 *   back: import('./kanban-back.js').BackAsk | null,
 *   folds: Map<number, boolean>,
 *   clock: () => Date,
 *   now: Date,
 * }} props `isHere` whether the agent of the run is among these steps, and not in a session after them
 */
export function Steps({ kanban, item, run, part, feed, control, live, working, isHere, picks, askReview, back, folds, clock, now }) {
  const [asked, setAsked] = useState(/** @type {import('./kanban-entry-filter.js').Asked} */ ({ group: 'all', find: '' }));
  const entries = useEntries(feed.steps, part.helper);
  const seen = seenOf(entries, asked);
  const own = ownWordsOf(seen);
  // A helper has steps of its own, and the run's turns are not among them.
  const turns = part.helper === null ? run.turns : NO_TURNS;
  const aside = useMemo(() => setAsideOf(feed.steps, turns, feed.older), [feed.steps, turns, feed.older]);
  const marks = marksOver(seen, aside);
  const narrowed = isNarrowed(asked);
  const goesOn = feed.older && !feed.readingOlder && feed.status === 'shown';
  const { box, below, onScroll, toEnd, stay, at, goAmong } = useReadingPlace(feed.steps.at(-1)?.seq ?? 0, {
    fill: (element) => {
      if (goesOn && !narrowed && element.clientHeight > 0 && element.scrollTop < NEAR_START) {
        kanban.readOlderSteps();
      }
    },
  });

  /** Whether it is known that the agent of a helper is not with it any more. @param {string | undefined} name */
  const isLeft = (name) => feed.helpers.some(({ helper, left }) => helper === name && left);
  const works = working && (part.helper === null || feed.helpers.some((one) => one.helper === part.helper && helperStateOf(one, true).atWork));
  const doing = works ? doingNow(entries) : null;
  /** @type {import('./kanban-entry-view.js').Drawing} */
  const drawing = {
    now,
    working: works,
    waits: run.standing.state === 'waiting_for_answer',
    folds,
    onUnfold: stay,
    helperState: (end, helper) => helperStateOf({ end, left: isLeft(helper) }, working),
    at,
    linkToCommands: takesCommandsOf(control, run) ? COMMANDS : null,
    linkToFile: (path) => (feed.changed === null || path.startsWith('/')
      ? null
      : { href: pathOf({ item, part: { run: part.run, helper: null, shows: 'changes', file: path } }), outside: false }),
    linkToOutput: (output) => ({ href: pathOf({ item, part: { run: part.run, helper: null, shows: 'output', output } }), outside: false }),
    pictureAt: (key) => wordPicturePath(part.run, key),
    linkTo: (helper) => ({ href: pathOf({ item, part: { ...part, helper } }), outside: false }),
    open: kanban.open,
    picks,
    askReview,
    aside,
    places: placesAt(back, feed.steps),
    goBack: (place) => kanban.ask('go-back', item, placeOfRunPicked(run.run, placeNamed(place))),
  };

  return [
    entries.length < 4 && !feed.older ? null : h(FeedFilters, {
      sizes: groupSizes(entries), older: feed.older, asked, ask: setAsked, own, at, go: (way) => goAmong(own, way),
    }),
    h(
      'div',
      {
        ref: box,
        class: 'session__scroll',
        tabIndex: 0,
        role: 'region',
        'aria-label': tr('Steps'),
        onScroll,
      },
      h(
        'div',
        { class: 'session__in' },
        feed.older
          ? h(
            'div',
            { class: 'session__older' },
            narrowed && goesOn
              ? [trCount('Only the last step was looked through.', 'Only the last {count} steps were looked through.', feed.steps.length), ' ', h('button', { type: 'button', class: 'mini', onClick: kanban.readOlderSteps }, tr('Look through older ones'))]
              : tr('Reading older steps…'),
          )
          : null,
        entries.length === 0 ? h(NoSteps, { kanban, run, part, isHere, feed }) : null,
        entries.length > 0 && seen.length === 0 ? h('p', { class: 'dim', role: 'status' }, tr('No step matches.')) : null,
        // One flat list, as a list within it is told from the next by its place and not by a key: older steps
        // above would then draw all the others anew, and what a person selected in them would be lost.
        seen.flatMap(({ seq, at, what }) => {
          const mark = marks.get(seq);
          return [
            ...(mark === undefined ? [] : [h(AsideMark, { key: `aside ${seq}`, words: mark })]),
            h(EntryView, { key: seq, seq, at, what, drawing }),
          ];
        }),
        feed.full ? h('p', { class: 'entry entry--note' }, tr('The run did more than is kept of one run. What came after this is only on its machine.')) : null,
        part.helper === null && isHere ? h(RunWhy, { run, control }) : null,
      ),
    ),
    h(
      'div',
      { class: 'session__foot' },
      below ? h('button', { type: 'button', class: 'btn session__newest', onClick: toEnd }, tr('New steps below')) : null,
      feed.status === 'failed' && entries.length > 0
        ? h('p', { class: 'nowline', role: 'alert' }, h('span', { class: 'nowline__what' }, tr('New steps could not be read.')), ' ', h('button', { type: 'button', class: 'mini', onClick: kanban.readNewSteps }, tr('Read them again')))
        : null,
      doing === null ? null : h(NowLine, { doing, live, clock }),
    ),
  ];
}
