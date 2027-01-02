// @ts-check
/**
 * A machine that takes commands from its member's browser while a case runs: it opens what was sealed with
 * the code its terminal shows, and seals what it answers. A case says what its files hold, of the commands, of
 * the pool of worktrees and of what its agents are given, what its project proposes, what it says of its pipelines, what comes of a change,
 * and what it finds when it looks itself over.
 */

import { sealing } from '../src/machine-seal.js';
import { answerSetupAsk, hearAll } from './machine-api.js';
import { CHECKOUT, MACHINE, keepsAsking } from './run-machine.js';

/** The code its terminal shows. */
export const CODE = 'ABCD-EFGH-JKLM-NPQR';

/** @param {string} name @param {string} command */
export const named = (name, command) => ({ name, command });

/** The commands as they stand. @param {Record<string, unknown>} [over] @returns {Record<string, unknown>} */
export const stands = (over = {}) => ({
  prepare: { rows: [] },
  checks: { rows: [named('unit', './check unit'), named('lint', './check lint'), named('types', './check types')] },
  before_push: { rows: [] },
  clean_up: { rows: [] },
  commands: { rows: ['./tool list'] },
  variables: { rows: ['EXAMPLE_HOME'] },
  copy: { rows: [] },
  digest: 'a'.repeat(64),
  made: [],
  ...over,
});

/** What a pool says that has all it must and no more. */
export const POOL_FIELDS = Object.freeze({
  count: 3,
  prepare: { is: './scripts/prepare' },
  reset: { is: './scripts/reset' },
  idle: null,
  idle_after: null,
  root: null,
  prefix: null,
  base: null,
});

/** How a checkout stands that has no pool, or, with `says`, one that has. @param {Record<string, unknown>} [over] @returns {Record<string, unknown>} */
export const poolStands = (over = {}) => ({
  says: 'none',
  defaults: { root: '/home/alice/widgets-worktrees', prefix: 'worktree', base: 'origin/main', idle_after: '30m' },
  digest: 'c'.repeat(64),
  made: [],
  worktrees: null,
  ...over,
});

/** A tool server that is a program. @param {string} name @param {string} command @param {readonly string[]} [args] */
export const program = (name, command, args = []) => ({ name, is: { program: { command, arguments: args } } });

/** What an agent is given that does the work of a profile, or of none. @param {string | null} profile @param {Record<string, unknown>} [over] */
export const works = (profile, over = {}) => ({ agent: { ...(profile === null ? {} : { profile }), role: 'implementer' }, environment: { rows: [] }, servers: [], ...over });

/** What an agent is given that reviews. @param {string | null} profile @param {Record<string, unknown>} [over] */
export const reviews = (profile, over = {}) => ({ agent: { ...(profile === null ? {} : { profile }), role: 'reviewer' }, environment: { rows: [] }, servers: null, ...over });

/** What the agents are given as it stands. @param {Record<string, unknown>} [over] @returns {Record<string, unknown>} */
export const toolsStand = (over = {}) => ({
  servers: { rows: [program('tracker', './bin/tracker-tools')] },
  agents: [works(null, { environment: { rows: [{ name: 'LOG_LEVEL', value: 'info' }] }, servers: ['tracker'] }), reviews(null), works('quick')],
  digest: 'e'.repeat(64),
  made: [],
  ...over,
});

/** A command of the project, as the machine found it. @param {string} row @param {string} command @param {Record<string, unknown>} [over] @returns {Record<string, unknown>} */
export const proposed = (row, command, over = {}) => ({
  id: `check:.:npm:${row}`,
  root: '',
  kind: 'npm',
  name: row,
  commands: [{ text: command, program: 'npm', is_here: true }],
  runs: [],
  said_by: [{ file: 'package.json', line: 7 }],
  certainty: 'named',
  in_workflow: false,
  part: 'checks',
  row,
  stands: 'new',
  is_marked: true,
  ...over,
});

/** The project of a checkout without run settings, as the machine found it. @param {Record<string, unknown>} [over] @returns {Record<string, unknown>} */
export const projectStands = (over = {}) => ({
  folder: '/home/alice/widgets',
  files: 42,
  has_settings: false,
  components: [{ root: '', kind: 'npm', name: 'widgets', file: 'package.json', packages: 0, is_known: true }],
  proposals: [proposed('test', 'npm test'), proposed('lint', 'npm run lint')],
  without_room: 0,
  not_named: [],
  questions: [],
  uncovered: [],
  not_read: { files: [], commands: {}, unfit_commands: 0, packages: 0, components: 0, proposals: 0, unnamed_files: 0, repositories: [] },
  base: { named: 'origin/main' },
  not_told: 0,
  digest: '1'.repeat(64),
  made: [],
  ...over,
});

/** A row as the page asks for it, and the row of the file it is made of: a named command, or one text. @typedef {{ was: number | null } & ({ name: string, command: string } | { text: string })} AskedRow */

/** What was asked about the commands, by its number at the server. @typedef {{ id: number, about: string, want: string, key?: string, gives_up?: string, seen?: string, wanted?: Readonly<Record<string, readonly AskedRow[]>>, despite?: string[] }} CommandsAsk */

/** What was asked to be changed. @template W @typedef {{ about: string, want: string, key?: string, seen?: string, wanted?: W, despite?: string[] }} ChangeAsk */

/**
 * A part of what the machine shows: what it answers whoever asks for it, and to a change, and the changes in
 * order.
 * @template W
 * @typedef {{ read: Record<string, unknown>, change: (ask: ChangeAsk<W>) => Record<string, unknown>, asked: ChangeAsk<W>[] }} Played
 */

/** What a pool is to say. @typedef {Readonly<Record<string, string | number | null>>} WantedPool */

/** What agents are to be given. @typedef {{ servers: readonly object[] | null, agents: readonly object[] }} WantedTools */

/** What becomes of the project's proposals, and the checks added to them. @typedef {{ proposals: Readonly<Record<string, string | { set: string }>>, checks: readonly { name: string, command: string }[] }} WantedProject */

/** What was asked about the pipelines. @typedef {{ about: string, want: string, name?: string, version?: number, draft?: unknown, supposed?: { outcomes: Record<string, string>, changed: string[] | null }, seen?: string | null, wanted?: unknown }} PipelinesAsk */

/** Plays what was asked. @template W @param {Played<W>} played @param {ChangeAsk<W>} ask */
function answerOf(played, ask) {
  if (ask.want === 'read') {
    return played.read;
  }
  played.asked.push(ask);
  return played.change(ask);
}

/**
 * @typedef {object} SealedMachine
 * @property {Record<string, unknown>} says what it says of itself when it asks what is wanted
 * @property {boolean} isClosed whether it opens nothing, and says without its seal that it takes no commands
 * @property {Record<string, unknown>} read what it answers whoever asks for its commands
 * @property {(ask: CommandsAsk) => unknown} change what it answers to a change; `undefined` for nothing
 * @property {CommandsAsk[]} asked the changes, in order, each as often as the machine was told of it
 * @property {Played<WantedPool>} pool
 * @property {Played<WantedTools>} tools
 * @property {Played<WantedProject>} project
 * @property {{ answer: (ask: PipelinesAsk) => Record<string, unknown>, asked: PipelinesAsk[] }} pipelines what it answers to each ask about them, and the asks in order
 * @property {readonly Record<string, unknown>[]} parts what it finds when it looks itself over
 * @property {() => Promise<void>} stop
 */

/**
 * Has the machine listen until it is stopped.
 * @param {string} baseUrl
 * @param {string} token the member's token
 * @returns {Promise<SealedMachine>}
 */
export async function takesCommands(baseUrl, token) {
  const { codeOf, open } = sealing({ subtle: crypto.subtle, random: (bytes) => crypto.getRandomValues(bytes) });
  const seal = await open(codeOf(CODE) ?? '', CHECKOUT);
  /** @type {SealedMachine} */
  const machine = {
    says: { shows_setup: true, takes_commands: true },
    isClosed: false,
    read: { stands: stands() },
    change: () => undefined,
    asked: [],
    pool: { read: { stands: poolStands() }, change: () => machine.pool.read, asked: [] },
    tools: { read: { stands: toolsStand() }, change: () => machine.tools.read, asked: [] },
    project: { read: { stands: projectStands() }, change: () => machine.project.read, asked: [] },
    pipelines: { answer: () => ({ closed: 'unusable' }), asked: [] },
    parts: [],
    stop: async () => stop(),
  };
  const stop = await keepsAsking(async () => {
    const { setupAsks } = await hearAll(baseUrl, token, CHECKOUT, MACHINE, machine.says);
    for (const ask of setupAsks) {
      if (ask.want !== 'sealed') {
        continue;
      }
      if (machine.isClosed) {
        await answerSetupAsk(baseUrl, token, CHECKOUT, ask.id, { closed: 'commands' });
        continue;
      }
      const opened = await seal.openAsk(ask.sealed);
      if (opened === null) {
        await answerSetupAsk(baseUrl, token, CHECKOUT, ask.id, 'not_opened');
        continue;
      }
      const text = new TextDecoder().decode(opened.body);
      /** @param {unknown} answer */
      const tell = async (answer) => {
        const sealed = await seal.sealAnswer(opened.number, new TextEncoder().encode(JSON.stringify(answer)));
        await answerSetupAsk(baseUrl, token, CHECKOUT, ask.id, { sealed });
      };
      const { about } = JSON.parse(text);
      if (about === 'pool') {
        await tell({ pool: answerOf(machine.pool, JSON.parse(text)) });
        continue;
      }
      if (about === 'tools') {
        await tell({ tools: answerOf(machine.tools, JSON.parse(text)) });
        continue;
      }
      if (about === 'project') {
        await tell({ project: answerOf(machine.project, JSON.parse(text)) });
        continue;
      }
      if (about === 'pipelines') {
        /** @type {PipelinesAsk} */
        const wants = JSON.parse(text);
        machine.pipelines.asked.push(wants);
        await tell({ pipelines: machine.pipelines.answer(wants) });
        continue;
      }
      if (about === 'check') {
        await tell({ check: { parts: machine.parts } });
        continue;
      }
      /** @type {CommandsAsk} */
      const wants = { id: ask.id, ...JSON.parse(text) };
      if (wants.want === 'change') {
        machine.asked.push(wants);
      }
      const commands = wants.want === 'read' ? machine.read : machine.change(wants);
      if (commands !== undefined) {
        await tell({ commands });
      }
    }
  });
  return machine;
}
