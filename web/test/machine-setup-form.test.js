// @ts-check
import assert from 'node:assert/strict';
import { test } from 'node:test';

import {
  asksNothing, begunAgent, branchOf, effortsOf, formOf, inProgram, isNewToOlder, leftWithout, limitOf, modelsOf, placeOf, placesOf, stopOf, typedWith, wantedOf, withBranch, withCopyOf,
  withNewProfile, withProfile, withoutProfile,
} from '../src/machine-setup-form.js';
import { movedTo } from '../src/machine-setup-moved.js';
import { fileSays as fileSaysBeside, goneSaid, staySaid, toolsSaid } from '../src/machine-setup-words.js';
import { NOTHING_MORE, agent, setup, standing } from './machine-setup-sample.js';

/** @typedef {import('../src/machine-setup-form.js').SetupForm} SetupForm */
/** @typedef {import('../src/machine-setup-form.js').Typed} Typed */

/** @param {SetupForm} form @param {(typed: Typed) => Typed} change @returns {SetupForm} */
const typing = (form, change) => ({ ...form, typed: change(form.typed) });

/** What the file says beside a form, where the page has “Agent tools…”. @param {SetupForm} form */
const fileSays = (form) => fileSaysBeside(form, true);

/** The profile of that name, which the form has. @param {Typed} typed @param {string} name */
const named = (typed, name) => {
  const profile = typed.profiles.find((one) => one.name === name);
  assert.ok(profile !== undefined, name);
  return profile;
};

/** What is asked by a form nothing was typed into. */
const NOTHING = {
  implementer: null,
  reviewer: null,
  profiles: [
    { name: 'careful', was: 'careful', implementer: 'left', reviewer: 'kept' },
    { name: 'other', was: 'other', implementer: 'kept', reviewer: 'left' },
  ],
  pipeline: null,
  base: null,
  branch_prefix: null,
  pull_request: { describe: true, draft: false, template: 'none', own_template: null },
};

test('what nobody touched is asked to stay, also what the page cannot say', () => {
  assert.deepEqual(wantedOf(formOf(standing())), NOTHING);
});

test('each field that was typed is asked for, and an empty one names nothing', () => {
  const form = typing(formOf(standing()), (typed) => typedWith(withBranch(typed, ' next '), {
    implementer: { ...typed.implementer, program: 'beta', model: ' beta-2 ', effort: '' },
    pipeline: 'quick',
    prefix: 'agents ',
    drafts: true,
    template: 'own',
    own: '## What\r\n',
  }));
  assert.deepEqual(wantedOf(form), {
    ...NOTHING,
    implementer: { program: 'beta', model: 'beta-2', effort: null },
    pipeline: 'quick',
    base: 'next',
    branch_prefix: 'agents',
    pull_request: { describe: true, draft: true, template: 'own', own_template: '## What' },
  });
});

test('a profile is copied, renamed, changed and deleted, and what stays of it is kept as the file has it', () => {
  const form = typing(formOf(standing()), (typed) => {
    const copied = withCopyOf(typed, named(typed, 'careful').key);
    const copy = named(copied, '');
    const changed = withProfile(withProfile(copied, copy.key, { name: 'quick' }), copy.key, { implementer: { program: 'beta', model: '', effort: 'low', ...NOTHING_MORE } });
    return withoutProfile(withoutProfile(changed, named(changed, 'careful').key), named(changed, 'other').key);
  });
  assert.deepEqual(wantedOf(form).profiles, [
    { name: 'quick', was: 'careful', implementer: { agent: { program: 'beta', model: null, effort: 'low' } }, reviewer: 'kept' },
  ]);
});

test('an agent of a profile has the limit the file sets for it, and one the profile begins to name that of the usual agent', () => {
  const { typed, standing: { setup: says } } = formOf(standing({ implementer: agent({ is_timed: true }) }));
  const careful = named(typed, 'careful');
  const copy = { ...careful, key: 'p9', name: 'quick' };
  const begun = { ...careful, implementer: begunAgent(careful, 'implementer', says) };
  assert.deepEqual(
    [limitOf(careful, 'reviewer', says), limitOf(copy, 'reviewer', says), limitOf(careful, 'implementer', says), limitOf(begun, 'implementer', says)],
    ['its', 'its', null, 'usual'],
  );
  const added = named(withNewProfile(typed, says), '');
  assert.deepEqual([limitOf(added, 'implementer', says), limitOf({ ...added, reviewer: begunAgent(added, 'reviewer', says) }, 'reviewer', says)], ['usual', null]);
  assert.equal(limitOf(named(typed, 'other'), 'implementer', says), null, 'the file names it without a limit');
});

test('two profiles that only change places are asked for, though the file would read alike', () => {
  const { careful } = setup().profiles;
  const form = formOf(standing({ profiles: { careful, slow: careful } }));
  assert.equal(asksNothing(form), true);
  const swapped = typing(form, (typed) => withProfile(withProfile(typed, 'p1', { name: 'slow' }), 'p2', { name: 'careful' }));
  assert.equal(asksNothing(swapped), false);
});

test('a new profile names one agent, and a role can be left again', () => {
  const before = formOf(standing());
  const form = typing(before, (typed) => {
    const added = withNewProfile(typed, before.standing.setup);
    const profile = named(added, '');
    return withProfile(added, profile.key, { name: 'new', implementer: null, reviewer: begunAgent(profile, 'reviewer', before.standing.setup) });
  });
  assert.deepEqual(wantedOf(form).profiles.at(-1), { name: 'new', was: null, implementer: 'left', reviewer: { agent: { program: null, model: null, effort: null } } });
});

test('an agent in a program yw does not know is changed only together with its program', () => {
  const form = formOf(standing());
  const { key } = named(form.typed, 'other');
  assert.equal(stopOf(form), null);
  const slower = typing(form, (typed) => withProfile(typed, key, { implementer: { program: '?', model: 'gamma-2', effort: '', ...NOTHING_MORE } }));
  assert.equal(stopOf(slower)?.place, `${key}.implementer.program`);
  const chosen = typing(form, (typed) => withProfile(typed, key, { implementer: { program: 'beta', model: 'gamma-2', effort: '', ...NOTHING_MORE } }));
  assert.equal(stopOf(chosen), null);
});

test('without a description there is no template to fill', () => {
  const form = formOf(standing({ pull_request: { describe: true, draft: false, template: 'own', own_template: { text: 'Mine' } } }));
  const off = typedWith(form.typed, { describes: false });
  assert.equal(off.template, 'none');
  assert.deepEqual(leftWithout({ ...form, typed: off }), ['r-0123456789ab']);
  assert.deepEqual(leftWithout(form), []);
});

test('nothing is left to ask for once somebody else had the file say what was typed', () => {
  const form = typing(formOf(standing()), (typed) => withoutProfile(withProfile(typed, 'p1', { name: ' swift ' }), 'p2'));
  const { careful } = setup().profiles;
  assert.equal(asksNothing(movedTo(form, standing({ profiles: { swift: careful } }))), true);
  assert.equal(asksNothing(movedTo(form, standing({ profiles: { swift: careful, other: careful } }))), false);
  const twice = typing(form, (typed) => withProfile(withCopyOf(typed, 'p1'), 'p2', { name: 'swift' }));
  assert.equal(asksNothing(movedTo(twice, standing({ profiles: { swift: careful } }))), false);
});

test('blank space around a word that nobody changed does not stand over what somebody else wrote there', () => {
  const form = typing(formOf(standing()), (typed) => {
    const { key, implementer } = named(typed, 'other');
    return withProfile(typedWith(withBranch(typed, 'main '), { implementer: { ...typed.implementer, model: 'alpha-large ' } }), key, {
      implementer: implementer === null ? null : { ...implementer, model: ' gamma-1' },
    });
  });
  assert.equal(stopOf(form), null);
  const { careful } = setup().profiles;
  const moved = movedTo(form, standing({
    base: { remote: { remote: 'origin', branch: 'release' } },
    implementer: agent({ program: { named: 'beta' } }),
    profiles: { careful, other: { implementer: agent({ program: { named: 'beta' }, model: 'beta-2' }), reviewer: null } },
  }));
  assert.equal(asksNothing(moved), true);
});

test('when the file changed, what was typed stays, the rest follows the file, and the file is quoted beside each difference', () => {
  const before = typing(formOf(standing()), (typed) => withProfile(
    typedWith(withBranch(typed, 'next'), { reviewer: { ...typed.reviewer, program: 'beta' } }),
    named(typed, 'careful').key,
    { implementer: { program: 'alpha', model: '', effort: '', ...NOTHING_MORE } },
  ));
  assert.equal(fileSays(before).size, 0);
  const { careful } = setup().profiles;
  const moved = movedTo(before, standing({
    base: { remote: { remote: 'origin', branch: 'release' } },
    branch_prefix: 'agents',
    profiles: { careful: { ...careful, reviewer: agent({ program: { named: 'alpha' } }) }, late: careful },
  }));
  assert.equal(branchOf(moved.typed.base), 'next');
  assert.equal(moved.typed.prefix, 'agents');
  assert.deepEqual(moved.typed.profiles.map(({ name }) => name), ['careful', 'late']);
  const { key, implementer, reviewer } = named(moved.typed, 'careful');
  assert.deepEqual([implementer?.program, reviewer?.program], ['alpha', 'alpha']);
  assert.deepEqual([...fileSays(moved)], [
    ['reviewer', 'nothing named'],
    [`${key}.implementer`, 'nothing named'],
    ['base', 'release'],
  ]);
});

test('a profile the file has no more is a new one when it was changed, and gone when it was not', () => {
  const form = typing(formOf(standing()), (typed) => withProfile(typed, named(typed, 'careful').key, { name: 'swift' }));
  const moved = movedTo(form, standing({ profiles: {} }));
  assert.deepEqual(wantedOf(moved).profiles, [
    { name: 'swift', was: null, implementer: 'left', reviewer: { agent: { program: 'beta', model: null, effort: 'high' } } },
  ]);
  const deleted = typing(formOf(standing()), (typed) => withoutProfile(typed, named(typed, 'careful').key));
  assert.deepEqual(movedTo(deleted, standing({ base: { local: 'next' } })).typed.profiles.map(({ name }) => name), ['other']);
  const { careful } = setup().profiles;
  const replaced = movedTo(formOf(standing()), standing({ profiles: { careful, late: careful } }));
  assert.deepEqual(replaced.typed.profiles.map(({ key, name }) => [key, name]), [['p1', 'careful'], ['p3', 'late']], 'a new one is not taken for the one that is gone');
});

test('a profile the file got meanwhile stands beside one of its name, and is the same one where both say the same', () => {
  const form = typing(formOf(standing()), (typed) => withProfile(typed, named(typed, 'careful').key, { name: 'quick' }));
  const { careful, other } = setup().profiles;
  const untimed = { ...careful, reviewer: { ...careful.reviewer, is_timed: false } };
  for (const quick of [other, untimed]) {
    const unlike = movedTo(form, standing({ profiles: { careful, other, quick } }));
    assert.deepEqual(wantedOf(unlike).profiles.map(({ name, was }) => [name, was]), [['quick', 'careful'], ['other', 'other'], ['quick', 'quick']]);
  }
  const made = movedTo(form, standing({ profiles: { other, quick: careful }, base: { local: 'next' } }));
  assert.deepEqual(wantedOf(made).profiles.map(({ name, was, reviewer }) => [name, was, reviewer]), [['quick', 'quick', 'kept'], ['other', 'other', 'left']]);
});

test('names that somebody else gave the same profiles are not given once more, and what was typed of them stays', () => {
  const [one, two, three] = ['model-1', 'model-2', 'model-3'].map((model) => ({ implementer: agent({ model }), reviewer: null }));
  /** @param {Record<string, string>} names the new name of each profile that keeps one */
  const naming = (names) => (/** @type {Typed} */ typed) => typedWith(typed, {
    profiles: typed.profiles.flatMap((profile) => (names[profile.name] === undefined ? [] : [{ ...profile, name: names[profile.name] ?? '' }])),
  });
  for (const [names, now, moved] of /** @type {const} */ ([
    // They change places, and one is changed besides.
    [{ a: 'b', b: 'a' }, { a: two, b: three }, [['b', 'b', 'model-1'], ['a', 'a', 'model-2']]],
    // One takes the name of the next, and the last a new one.
    [{ a: 'b', b: 'c' }, { b: one, c: three }, [['b', 'b', 'model-1'], ['c', 'c', 'model-2']]],
    // One takes the name of a deleted one.
    [{ a: 'b' }, { b: one }, [['b', 'b', 'model-1']]],
    // The same, and what stands there by now is no word of either: the person's own is asked for.
    [{ a: 'b' }, { b: three }, [['b', 'b', 'model-1']]],
    // Of two that were to change places one is there no more, and what it said is not taken from the other.
    [{ a: 'b', b: 'a' }, { b: one }, [['b', 'b', 'model-1'], ['a', null, 'model-2']]],
    // The first is gone, and what has its new name is still the second.
    [{ a: 'b', b: 'c' }, { b: three }, [['b', null, 'model-1'], ['c', 'b', 'model-3']]],
    // The first now says what the second is to say under its name.
    [{ a: 'b', b: 'a' }, { a: two, b: two }, [['b', null, 'model-1'], ['a', 'a', 'model-2']]],
    // Only the first was changed, so both still have their names.
    [{ a: 'b', b: 'a' }, { a: three, b: two }, [['b', 'a', 'model-3'], ['a', 'b', 'model-2']]],
    // The first is gone, and nothing says that the other is made of it.
    [{ a: 'b' }, { b: two }, [['b', null, 'model-1']]],
  ])) {
    const form = typing(formOf(standing({ profiles: { a: one, b: two } })), naming(names));
    const { profiles } = movedTo(form, standing({ profiles: now })).typed;
    assert.deepEqual(profiles.map(({ name, was, implementer }) => [name, was, implementer?.model]), moved);
  }
});

test('a name is asked for where its profile says what it said before, though another one was given meanwhile', () => {
  const says = (/** @type {boolean} */ is_timed) => ({ implementer: agent({ model: 'model-1', is_timed }), reviewer: null });
  /** @param {Typed} typed @param {string} name */
  const withCopyNamed = (typed, name) => {
    const copied = withCopyOf(typed, named(typed, 'b').key);
    const copy = copied.profiles.find((one) => !typed.profiles.some(({ key }) => key === one.key));
    assert.ok(copy !== undefined);
    return withProfile(copied, copy.key, { name });
  };
  /** @param {object} a @param {object} b */
  const copiedTwice = (a, b) => typing(formOf(standing({ profiles: { a, b } })), (typed) => withCopyNamed(withCopyNamed(withoutProfile(typed, named(typed, 'a').key), 'a'), 'c'));
  const b = says(false);
  for (const a of [says(false), says(true)]) {
    const { profiles } = movedTo(copiedTwice(a, b), standing({ profiles: { a, b, c: b } })).typed;
    assert.deepEqual(new Map(profiles.map(({ name, was }) => [name, was])), new Map([['a', 'b'], ['b', 'b'], ['c', 'c']]));
  }
  // The profile that was to have two copies has one of their names, and the other name has another agent.
  const late = { implementer: agent({ model: 'model-2' }), reviewer: null };
  const { profiles } = movedTo(copiedTwice(says(true), b), standing({ profiles: { a: late, c: b } })).typed;
  assert.deepEqual(new Map(profiles.map(({ name, was, implementer }) => [name, [was, implementer?.model]])), new Map([['a', ['a', 'model-1']], ['c', ['c', 'model-1']]]));
});

test('a template that begins with a mark no reader sees is not taken for one that was typed', () => {
  const look = { describe: true, draft: false, template: 'own', own_template: { text: '\uFEFFSummary' } };
  const form = typing(formOf(standing({ pull_request: look })), (typed) => withBranch(typed, 'next'));
  assert.equal(wantedOf(form).pull_request.own_template, null);
  const moved = movedTo(form, standing({ pull_request: { ...look, own_template: { text: 'Theirs' } } }));
  assert.equal(moved.typed.own, 'Theirs');
  assert.equal(fileSays(movedTo(form, standing({ pull_request: look, branch_prefix: 'agents' }))).size, 1);
});

test('a base that only the file can change now is not asked for, and what was typed there stays', () => {
  const form = typing(formOf(standing()), (typed) => withBranch(typed, 'release/2'));
  const moved = movedTo(form, standing({ base: 'in_file' }));
  assert.deepEqual([branchOf(moved.typed.base), wantedOf(moved).base, asksNothing(moved)], ['release/2', null, true]);
});

test('what somebody else wrote as the person typed it is theirs to change or delete after that', () => {
  const says = (/** @type {string | null} */ model, /** @type {boolean} */ is_timed) => agent({ program: { named: 'beta' }, model, is_timed, has_variables: is_timed, has_tool_servers: is_timed });
  const careful = (/** @type {string | null} */ model, /** @type {boolean} */ is_timed) => ({ profiles: { careful: { implementer: null, reviewer: says(model, is_timed) } } });
  /** The usual agents, both alike. @param {string | null} model @param {boolean} is_timed */
  const usual = (model, is_timed) => ({ implementer: says(model, is_timed), reviewer: says(model, is_timed) });
  const begun = formOf(standing({ ...careful(null, true), ...usual(null, true) }));
  const typed = typing(begun, (all) => {
    const { key, reviewer } = named(all, 'careful');
    const changed = typedWith(withBranch(all, 'next'), {
      implementer: { ...all.implementer, model: 'model-1' }, reviewer: { ...all.reviewer, model: 'model-1' }, prefix: 'agents',
    });
    return withProfile(changed, key, { reviewer: reviewer && { ...reviewer, model: 'model-1' } });
  });
  const base = (/** @type {string} */ branch) => ({ base: { remote: { remote: 'fork', branch } } });
  const once = movedTo(typed, standing({ ...careful('model-1', false), ...base('next'), ...usual('model-1', false) }));
  assert.deepEqual([...fileSays(once).keys()], ['implementer', 'reviewer', 'p1.reviewer', 'base', 'branch_prefix']);
  for (const then of [
    { profiles: {}, ...base('main'), ...usual('model-2', false) },
    { ...careful('model-2', false), ...base('late'), ...usual(null, true) },
  ]) {
    const twice = movedTo(once, standing(then));
    assert.deepEqual([...fileSays(twice).keys()], ['branch_prefix']);
    assert.deepEqual({ ...twice.typed, prefix: '' }, formOf(standing(then)).typed);
  }
});

test('an agent that a profile leaves and names again has the limit the file sets for it there', () => {
  const moved = movedTo(formOf(standing()), standing({ branch_prefix: 'agents' }));
  const { key, reviewer } = named(moved.typed, 'careful');
  const again = typing(moved, (typed) => withProfile(typed, key, {
    reviewer: { ...begunAgent({ was: 'careful' }, 'reviewer', moved.standing.setup), program: reviewer?.program ?? '', effort: reviewer?.effort ?? '' },
  }));
  assert.equal(fileSays(again).size, 0);
});

test('a new profile is told apart from one of its name in the file by what it is to get from the usual agents', () => {
  for (const [fact, hasTools, words] of /** @type {const} */ ([
    ['is_timed', true, 'a time limit, which only the file sets'],
    ['has_variables', true, 'variables, which “Agent tools…” sets'],
    ['has_tool_servers', true, 'tool servers, which “Agent tools…” sets'],
    ['has_variables', false, 'variables, which .git/yw/run.toml on that machine sets'],
  ])) {
    for (const [usual, there, says] of /** @type {const} */ ([
      [true, true, ''],
      [false, true, `, with ${words}`],
      [true, false, `, without ${words}`],
    ])) {
      const both = (/** @type {boolean} */ is) => ({ implementer: agent({ [fact]: is }), reviewer: agent({ [fact]: is }) });
      const now = { ...both(usual), profiles: { careful: both(there) } };
      const moved = movedTo(formOf(standing(now)), standing({ ...now, branch_prefix: 'agents' }));
      const anew = typing(moved, (typed) => withNewProfile(withoutProfile(typed, named(typed, 'careful').key), moved.standing.setup));
      const { key } = named(anew.typed, '');
      const said = fileSaysBeside(typing(anew, (typed) => withProfile(typed, key, { name: 'careful' })), hasTools);
      assert.equal(said.get(`${key}.implementer`), says === '' ? undefined : `nothing named${says}`);
      assert.equal(said.get(`${key}.reviewer`), `nothing named${says}`, 'a role it leaves');
    }
  }
});

test('beside each agent of a profile it is said what becomes of the variables and tool servers of the file', () => {
  const given = { has_variables: true, has_tool_servers: true };
  const { typed, standing: { setup: says } } = formOf(standing({
    implementer: agent({ has_variables: true }),
    profiles: { careful: { implementer: agent(given), reviewer: agent({ has_variables: true }) }, open: { implementer: null, reviewer: agent() } },
  }));
  const [careful, open] = [named(typed, 'careful'), named(typed, 'open')];
  const begun = { ...open, implementer: begunAgent(open, 'implementer', says) };
  for (const [hasTools, where] of /** @type {const} */ ([
    [true, '“Agent tools…”'],
    [false, '.git/yw/run.toml on that machine'],
  ])) {
    const stay = `Its variables and tool servers are set in ${where} and stay.`;
    assert.equal(toolsSaid(careful, 'implementer', says, hasTools), stay);
    assert.equal(toolsSaid({ ...careful, key: 'p9', name: 'quick' }, 'implementer', says, hasTools), stay, 'renamed or copied');
    assert.equal(staySaid(says.implementer, hasTools), `Its variables are set in ${where} and stay.`, 'a usual one');
    assert.equal(toolsSaid({ ...careful, implementer: null }, 'implementer', says, hasTools), `The variables and tool servers that ${where} sets for it here are not kept.`);
    assert.equal(toolsSaid(begun, 'implementer', says, hasTools), `It gets the variables that ${where} sets for the usual one, if its program takes them.`);
  }
  assert.deepEqual([toolsSaid(open, 'implementer', says, true), toolsSaid(open, 'reviewer', says, true)], [null, null], 'a role it leaves to the usual one, and an agent that has none');
});

test('a profile that nothing is made of any more is told to go with the variables and tool servers of its agents', () => {
  const says = standing({ profiles: {
    careful: { implementer: agent({ has_variables: true }), reviewer: null },
    night: { implementer: agent({ has_tool_servers: true }), reviewer: agent({ has_variables: true }) },
    plain: { implementer: agent(), reviewer: null },
  } });
  const { typed } = formOf(says);
  assert.deepEqual(goneSaid(typed, says.setup, true), []);
  const renamed = withProfile(typed, named(typed, 'careful').key, { name: 'thorough' });
  const without = withoutProfile(withoutProfile(renamed, named(renamed, 'night').key), named(renamed, 'plain').key);
  assert.deepEqual(goneSaid(without, says.setup, true), ['Saving deletes the profile night with the variables and tool servers that “Agent tools…” sets for it.']);
  assert.deepEqual(goneSaid(without, says.setup, false), ['Saving deletes the profile night with the variables and tool servers that .git/yw/run.toml on that machine sets for it.']);
});

test('a template the person chose or wrote keeps the text it fills on, and the file is quoted beside both', () => {
  const look = { describe: true, draft: false, template: 'none', own_template: 'absent' };
  const off = { ...look, describe: false };
  const mine = { ...look, template: 'own', own_template: { text: 'Mine' } };
  for (const [before, change] of /** @type {const} */ ([
    [look, { template: 'own', own: 'New' }],
    [mine, { own: 'New' }],
  ])) {
    const moved = movedTo(typing(formOf(standing({ pull_request: before })), (typed) => typedWith(typed, change)), standing({ pull_request: off }));
    const { describes, template, own } = moved.typed;
    assert.deepEqual([describes, template, own], [true, 'own', 'New']);
    assert.deepEqual(['pull_request.describe', 'pull_request.template'].map((place) => fileSays(moved).get(place)), ['off', 'None']);
  }
  const untouched = movedTo(formOf(standing({ pull_request: mine })), standing({ pull_request: off }));
  assert.deepEqual([untouched.typed.describes, untouched.typed.template], [false, 'none']);
});

test('a refused field is found by its profile, wherever that stands in the list', () => {
  const { typed } = formOf(standing());
  const { key } = named(typed, 'other');
  assert.equal(placeOf(typed, 'profiles.1.implementer.model'), `${key}.implementer.model`);
  assert.equal(placeOf(typed, 'profiles'), 'profiles');
  const places = placesOf(typed);
  assert.ok(places.includes(`${key}.implementer.model`) && places.includes('base') && places.includes(key));
  assert.ok(!places.includes(`${key}.reviewer.model`) && !places.includes('profiles') && !places.includes('pull_request.own_template'));
  assert.ok(!placesOf(formOf(standing({ base: 'in_file' })).typed).includes('base'));
});

test('an agent is offered the reasoning of its program, and of every one the machine can choose where none is named', () => {
  const { programs } = standing();
  assert.deepEqual(effortsOf(programs, 'alpha'), ['low', 'high', 'most']);
  assert.deepEqual(effortsOf(programs, '', 'alpha'), ['low', 'high', 'most']);
  assert.deepEqual(effortsOf(programs, 'delta'), ['low']);
  assert.deepEqual(effortsOf(programs, ''), ['low', 'high']);
  assert.deepEqual(effortsOf(programs, '?'), ['low', 'high']);
});

test('an agent is offered the models of its program, and those that every one the machine can choose has where none is named', () => {
  const [alpha, beta, delta] = standing().programs;
  assert.ok(alpha !== undefined && beta !== undefined && delta !== undefined);
  const programs = [
    { ...alpha, models: ['example-model', 'example-quick', 'example-large'] },
    { ...beta, models: ['example-large', 'example-other', 'example-model'] },
    { ...delta, models: ['example-apart'] },
  ];
  assert.deepEqual(modelsOf(programs, 'beta'), ['example-large', 'example-other', 'example-model']);
  assert.deepEqual(modelsOf(programs, '', 'delta'), ['example-apart']);
  assert.deepEqual(modelsOf(programs, ''), ['example-model', 'example-large']);
});

test('an agent put to another program keeps no model, and its reasoning only where the other can be told it', () => {
  const { programs } = standing();
  const agent = { ...NOTHING_MORE, program: 'alpha', model: 'alpha-large', effort: 'high', isTimed: true };
  assert.deepEqual(inProgram(agent, 'beta', programs), { ...agent, program: 'beta', model: '' });
  assert.deepEqual(inProgram({ ...agent, effort: 'most' }, 'beta', programs), { ...agent, program: 'beta', model: '', effort: '' });
});

test('a file that begins to say what an older yw does not know is told', () => {
  const form = formOf(standing());
  assert.equal(isNewToOlder(form), false);
  assert.equal(isNewToOlder(typing(form, (typed) => typedWith(typed, { prefix: ' ' }))), false);
  assert.equal(isNewToOlder(typing(form, (typed) => typedWith(typed, { prefix: 'agents' }))), true);
  assert.equal(isNewToOlder(typing(form, (typed) => typedWith(typed, { template: 'own' }))), true);
  const already = formOf(standing({ branch_prefix: 'agents' }));
  assert.equal(isNewToOlder(typing(already, (typed) => typedWith(typed, { prefix: 'bots' }))), false);
});
