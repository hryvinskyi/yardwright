import assert from 'node:assert/strict';
import { test } from 'node:test';

import { UNREAD } from '../src/kanban-brief.js';
import { heldAlready, startOffer } from '../src/kanban-start.js';
import { UNCHOSEN, onMachine, settle, startStops } from '../src/kanban-start-choice.js';
import { alice, billing, bob, card, claim, item, known, machine, order, pair, pullOf, ticket } from './kanban-sample.js';

const cart = { label: 'cart', full: 'web:cart', href: '/ui/areas/web:cart' };
const inApi = card({ areas: [billing] });
const mac = machine();
const studio = machine({ listener: 'a11ce001a11ce001a11ce001a11ce001', id: '00000000000000000000000000000a12', host: 'alice-studio' });
const web = machine({ listener: 'a11ce002a11ce002a11ce002a11ce002', repository: 'web' });

/** @typedef {import('../src/kanban-start.js').Ground} Ground */

/**
 * What the form offers for an item that was read as the board shows it, unless told otherwise.
 * @param {Ground['control']} control
 * @param {import('../src/kanban-cards.js').Card} [on]
 * @param {Partial<Ground>} [over]
 */
const offer = (control, on = inApi, over = {}) => startOffer({
  control, card: on, brief: { status: 'shown', item: item({ areas: on.areas }) }, board: { me: 'alice', taken: [] }, added: [], goesOnIn: null, ...over,
});

/**
 * What it offers for an item in `api:billing`, which another claim, for #5, keeps from a new one.
 * @param {import('../src/kanban-cards.js').Way} way
 * @param {import('../src/kanban-cards.js').TakenArea['holder']} [holder]
 */
const withBillingTaken = (way, holder = bob) =>
  offer(known([mac]), inApi, { board: { me: 'alice', taken: [{ area: billing.full, way, holder, ticket: ticket(5) }] } });

test('an item that the viewer holds is not taken by hand a second time, though its form opens for their agents', () => {
  assert.match(heldAlready(card({ claim: claim({ mine: true }) })) ?? '', /^You hold it already/);
  assert.equal(heldAlready(card()), null);
});

test('a machine fits an item when it listens in a repository of its areas, and any fits an item without areas', () => {
  const fits = (/** @type {import('../src/kanban-cards.js').Card} */ on) => offer(known([mac, web]), on).machines.map((one) => one.fits);
  assert.deepEqual(fits(inApi), [true, false]);
  assert.deepEqual(fits(card({ areas: [billing, cart] })), [true, true]);
  assert.deepEqual(fits(card()), [true, true]);
});

test('a machine fits by the areas the item had when it was read, and by those the person adds only when it names none', () => {
  const read = offer(known([mac, web]), inApi, { brief: { status: 'shown', item: item({ areas: [cart] }) } }).machines;
  assert.deepEqual(read.map(({ fits }) => fits), [false, true]);
  const named = offer(known([mac, web]), inApi, { added: [cart.full] }).machines;
  assert.deepEqual(named.map(({ fits }) => fits), [true, false]);
  const [inOther, right] = offer(known([mac, web]), card(), { added: [cart.full] }).machines;
  assert.equal(right?.fits, true);
  assert.equal(inOther?.fits, false);
  assert.equal(inOther?.note, 'The areas you added are in web.');
});

test('an area the person adds decides nothing while another claim keeps it from theirs', () => {
  const inWeb = (/** @type {import('../src/kanban-cards.js').Way} */ way) => offer(known([mac, web]), card(), {
    added: [cart.full], board: { me: 'alice', taken: [{ area: cart.full, way, holder: bob, ticket: ticket(5) }] },
  }).machines.map(({ fits }) => fits);
  assert.deepEqual(inWeb('held'), [true, true]);
  assert.deepEqual(inWeb('waited'), [true, true]);
  assert.deepEqual(inWeb('handed_over'), [false, true], 'the claim gets it once it is handed over');
});

test('a machine that does not fit says why, and one without room that the start waits', () => {
  const [full, unfit] = offer(known([machine({ room: 0 }), web])).machines;
  assert.match(full?.note ?? '', /No room now/);
  assert.equal(full?.fits, true);
  assert.equal(unfit?.note, 'The areas of this item are in api.');
});

test('a machine that could not open the pull request is passed over for one that can, and says what to run there', () => {
  const both = offer(known([machine({ lacks: ['forge_sign_in'] }), studio]));
  assert.equal(both.obstacle, null);
  assert.deepEqual(settle(UNCHOSEN, both), { who: 'agents', machine: studio, profile: null, pipeline: null });
  assert.equal(both.machines[0]?.remedy?.command, 'gh auth login');
});

test('a machine that could not open the pull request takes a run that ends with an answer, once the person chooses it', () => {
  const answers = machine({ lacks: ['forge_sign_in'], pipelines: [{ name: 'research', title: 'An answer', why: null, answerOnly: true }] });
  const one = offer(known([answers]));
  assert.equal(one.obstacle, null);
  assert.equal(one.machines[0]?.note, 'Only a run by a pipeline that ends with an answer can start there. There gh is not signed in, so a run could not open its pull request.');
  assert.equal(one.machines[0]?.remedy?.command, 'gh auth login');
  const mine = settle(UNCHOSEN, one);
  assert.equal(mine.who, 'me');
  const agents = settle({ ...mine, who: 'agents' }, one);
  assert.equal(agents.machine, answers);
  assert.match(startStops(agents, one, 'shown') ?? '', /Choose a pipeline that ends with an answer, or another machine\.$/);
  assert.equal(startStops({ ...agents, pipeline: 'research' }, one, 'shown'), null);
  assert.equal(settle(UNCHOSEN, offer(known([answers, studio]))).machine, studio, 'one that lacks nothing goes before it');
});

/** @type {[string, ReturnType<typeof offer>, RegExp, string | null][]} */
const OBSTACLES = [
  ['no machine listens', offer(known([]), card()), /None of your machines listens/, 'yw run listen'],
  ['none that listens fits, naming the repository', offer(known([web])), /None of your machines listens for api/, 'yw run listen'],
  ['the machine that listens has no gh', offer(known([machine({ lacks: ['forge_tool'] })])), /alice-mac listens\. There gh is not installed/, 'gh auth login'],
  ['its gh is not signed in', offer(known([web, machine({ lacks: ['forge_sign_in'] })])), /alice-mac listens\. There gh is not signed in/, 'gh auth login'],
  ['the read of the machines failed, whatever was read before', offer(known([mac], [], 'failed')), /not known now/, null],
  ['a machine was asked to start the item already', offer(known([mac], [order()])), /alice-mac is asked to start it already/, null],
  ['somebody holds an area the item names, which a run always takes', withBillingTaken('held'), /bob holds api:billing/, null],
  ['a claim of another member waits for such an area', withBillingTaken('waited'), /the claim of bob for #5 already waits for api:billing/, null],
  ['a claim of their own waits for it', withBillingTaken('waited', alice), /your claim for #5 already waits for api:billing/, null],
];

for (const [when, { obstacle }, words, command] of OBSTACLES) {
  test(`agents cannot be chosen when ${when}`, () => {
    assert.match(obstacle?.words ?? '', words);
    assert.equal(obstacle?.remedy?.command ?? null, command);
  });
}

test('agents can be chosen when a machine fits, whatever else it was asked, also after a start that came to nothing or for an area held for clean-up', () => {
  assert.equal(offer(known([mac])).obstacle, null);
  assert.equal(offer(known([mac], [order({ item: 8 }), order({ kind: 'stop' })])).obstacle, null);
  assert.equal(offer(known([mac], [order({ standing: 'refused' })])).obstacle, null);
  assert.equal(withBillingTaken('handed_over').obstacle, null);
});

/** The item of #7 while alice holds it in review with these pull requests. @param {Partial<import('../src/kanban-cards.js').Card>} [over] */
const inReview = (over = {}) => card({
  areas: [billing], column: 'review', claim: claim(), pulls: [pullOf('acme/widgets#57')], ...over,
});

/** A pull request the form means by its number. @param {number} number */
const numbered = (number) => ({ number, path: null });

/** @type {[string, Ground['goesOnIn'], import('../src/kanban-cards.js').Card, import('../src/kanban-cards.js').TakenArea['holder'], number, boolean][]} */
const OWN_CLAIM = [
  ['goes on in the pull request of that claim', numbered(57), inReview(), alice, 7, true],
  ['begins elsewhere', null, inReview(), alice, 7, false],
  ['goes on in another pull request', numbered(157), inReview(), alice, 7, false],
  ['goes on in one of that number in another repository', { number: 57, path: 'acme/web' }, inReview(), alice, 7, false],
  ['goes on in one that the claim does not name', numbered(57), inReview({ pulls: [] }), alice, 7, false],
  ['finds the claim at work', numbered(57), inReview({ column: 'working' }), alice, 7, false],
  ['finds the claim with another run', numbered(57), inReview({ claim: claim({ byRun: true }) }), alice, 7, false],
  ['finds the area with another claim of theirs', numbered(57), inReview(), alice, 5, false],
  ['finds the area with another member', numbered(57), inReview(), bob, 7, false],
];

for (const [what, goesOnIn, on, holder, holds, isFree] of OWN_CLAIM) {
  test(`an area the person holds ${isFree ? 'lets a run through' : 'keeps a run out'} that ${what}`, () => {
    const taken = [{ area: billing.full, way: /** @type {const} */ ('held'), holder, ticket: ticket(holds) }];
    assert.equal(offer(known([mac]), on, { board: { me: 'alice', taken }, goesOnIn }).obstacle === null, isFree);
  });
}

test('agents are chosen from the start when a machine fits, with that machine when it is the only one', () => {
  assert.deepEqual(settle(UNCHOSEN, offer(known([mac, web]))), { who: 'agents', machine: mac, profile: null, pipeline: null });
  assert.deepEqual(settle(UNCHOSEN, offer(known([mac, studio]))), { who: 'agents', machine: null, profile: null, pipeline: null });
  assert.equal(settle(UNCHOSEN, offer(known([]))).who, 'me');
  assert.equal(settle(UNCHOSEN, offer(known([], [], 'failed'))).who, 'me');
});

test('the form chooses nothing by itself before both the machines and the item are read', () => {
  assert.deepEqual(settle(UNCHOSEN, offer(known([], [], 'reading'))), UNCHOSEN);
  const unread = offer(known([mac, web]), inApi, { brief: UNREAD });
  assert.deepEqual(settle(UNCHOSEN, unread), UNCHOSEN);
  assert.equal(startStops(UNCHOSEN, unread, 'reading'), 'Reading what the item says…');
  const agents = /** @type {const} */ ({ who: 'agents', machine: null, profile: null, pipeline: null });
  assert.deepEqual(settle(agents, unread), agents, 'the item may turn out to be for another machine');
});

test('what is chosen never turns to something else while the form is open', () => {
  const mine = settle(UNCHOSEN, offer(known([])));
  assert.equal(settle(mine, offer(known([mac]))).who, 'me', 'a machine that begins to listen does not make the agents claim it');
  const agents = settle(UNCHOSEN, offer(known([mac])));
  assert.deepEqual(settle(agents, offer(known([studio]))), agents, 'another machine does not take the place of the one chosen');
  assert.equal(settle({ ...agents, pipeline: 'plan' }, offer(known([mac]))).pipeline, 'plan');
});

test('a start goes out once a machine is chosen that listens and can start the item; a claim of the person’s own always does', () => {
  const two = offer(known([mac, studio]));
  assert.equal(startStops({ who: 'agents', machine: null, profile: null, pipeline: null }, two, 'shown'), 'Choose a machine.');
  assert.equal(startStops({ who: 'agents', machine: studio, profile: null, pipeline: null }, two, 'shown'), null);
  assert.match(startStops({ who: 'agents', machine: studio, profile: null, pipeline: null }, offer(known([mac])), 'shown') ?? '', /alice-studio does not listen any more/);
  assert.equal(
    startStops({ who: 'agents', machine: mac, profile: null, pipeline: null }, offer(known([mac, web]), card({ areas: [cart] })), 'shown'),
    'The areas of this item are in web. Choose another machine.',
    'a machine that listens is not said to have stopped when the item turns out to be for another',
  );
  assert.notEqual(startStops({ who: 'agents', machine: mac, profile: null, pipeline: null }, offer(known([])), 'shown'), null);
  assert.equal(startStops({ who: 'me', machine: null, profile: null, pipeline: null }, offer(known([], [], 'failed')), 'failed'), null);
  assert.notEqual(startStops(UNCHOSEN, offer(known([], [], 'reading')), 'shown'), null, 'nobody is chosen yet');
});

test('agents get no item before the person has what it says before them', () => {
  const now = offer(known([mac]));
  const stops = (/** @type {import('../src/kanban-brief.js').Brief['status']} */ brief) => startStops({ who: 'agents', machine: mac, profile: null, pipeline: null }, now, brief);
  assert.equal(stops('reading'), 'Reading what the item says…');
  assert.match(stops('failed') ?? '', /could not be read/);
  assert.match(stops('missing') ?? '', /not in this project any more/);
  assert.equal(stops('shown'), null);
});

test('a start waits while no run can work with the agents chosen, and says so', () => {
  const listening = offer(known([machine({ agents: [pair(null)] })]));
  const stops = (/** @type {string | null} */ profile) => startStops({ who: 'agents', machine: mac, profile, pipeline: null }, listening, 'shown');
  assert.equal(stops(null), null);
  assert.equal(stops('quick'), 'alice-mac names no profile quick any more. Choose other agents.');
});

test('a profile stays chosen with another machine only when that machine names it too', () => {
  const chosen = /** @type {const} */ ({ who: 'agents', machine: mac, profile: 'quick', pipeline: null });
  const same = machine({ agents: [pair(null), pair('quick')] });
  assert.deepEqual(onMachine(chosen, same), { ...chosen, machine: same });
  assert.deepEqual(onMachine(chosen, studio), { ...chosen, machine: studio, profile: null });
});

test('a pipeline stays chosen with another machine only where that machine names it as one a run can follow', () => {
  const chosen = /** @type {const} */ ({ who: 'agents', machine: mac, profile: null, pipeline: 'plan' });
  const on = (/** @type {import('../src/kanban-control.js').Machine['pipelines']} */ pipelines) =>
    onMachine(chosen, machine({ pipelines })).pipeline;
  assert.equal(on([{ name: 'plan', title: 'A plan first', why: null, answerOnly: false }]), 'plan');
  assert.equal(on([{ name: 'plan', title: null, why: 'It does not fit.', answerOnly: false }]), null);
  assert.equal(on([{ name: 'bug', title: 'A test first', why: null, answerOnly: false }]), null);
});

test('a start waits while the chosen pipeline is gone from the machine', () => {
  assert.equal(
    startStops({ who: 'agents', machine: mac, profile: null, pipeline: 'plan' }, offer(known([mac])), 'shown'),
    'alice-mac names no pipeline plan any more. Choose another pipeline.',
  );
});
