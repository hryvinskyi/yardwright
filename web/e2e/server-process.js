// @ts-check
/**
 * The built `yw-server` as a child process: a project and two members created with its admin
 * commands, then served on an ephemeral loopback port over a temporary database. The child's
 * environment holds only what the server reads.
 */

import { execFile, spawn } from 'node:child_process';
import { once } from 'node:events';
import { existsSync } from 'node:fs';
import { copyFile, mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { promisify } from 'node:util';

const run = promisify(execFile);

/** How long the server may take to report the address it listens on, in milliseconds. */
const LISTEN_TIMEOUT_MS = 30_000;

/** The project every case runs in. */
export const PROJECT = 'widgets';

/** The settings of a server that sends mail, to a place on this computer where nothing takes it. */
export const SENDS_MAIL = Object.freeze({
  YW_PUBLIC_URL: 'https://yw.example.com',
  YW_SMTP_HOST: '127.0.0.1',
  YW_SMTP_SECURITY: 'none',
  YW_SMTP_FROM: 'yw@example.com',
});

/** The settings of a server whose admins make projects. */
export const ADMINS_MAKE_PROJECTS = Object.freeze({ YW_NEW_PROJECTS: 'admins' });

/**
 * @typedef {object} RunningServer
 * @property {string} url the base URL, `http://127.0.0.1:<port>`
 * @property {string} adminToken the admin `alice`'s token
 * @property {string} memberToken the member `bob`'s token
 * @property {string} database the path of the server's database file
 * @property {() => Promise<void>} kill ends the server outright, as a machine that loses its power does
 * @property {() => Promise<void>} startAgain starts it over the same database, at another address
 * @property {(copy: string) => Promise<void>} copyDatabase keeps a copy of the database of a server that was killed
 * @property {(copy: string) => Promise<void>} restoreDatabase puts that copy in the place of the database
 * @property {() => Promise<void>} stop ends the server and removes its database
 */

/**
 * The token an admin command printed on standard output.
 * @param {string} output
 * @returns {string}
 */
function tokenOf(output) {
  const token = output.trim();
  if (!/^yw_\S+$/.test(token)) {
    throw new Error('standard output of the admin command is not a token alone');
  }
  return token;
}

/**
 * Waits for the server's log to say where it listens.
 * @param {import('node:child_process').ChildProcessByStdio<null, import('node:stream').Readable, null>} child
 * @returns {Promise<string>} the address, `127.0.0.1:<port>`
 */
function listeningAddress(child) {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(
      () => reject(new Error('the server did not report an address in time')),
      LISTEN_TIMEOUT_MS,
    );
    child.once('exit', (code) => {
      clearTimeout(timer);
      reject(new Error(`the server exited with status ${code} before it listened`));
    });
    // The log is read until the server ends, so an unread pipe never stalls it.
    createInterface({ input: child.stdout }).on('line', (line) => {
      let entry;
      try {
        entry = JSON.parse(line);
      } catch {
        return;
      }
      const fields = entry?.fields;
      if (fields?.message === 'listening' && typeof fields.address === 'string') {
        clearTimeout(timer);
        resolve(fields.address);
      }
    });
  });
}

/**
 * Copies a database that no server has open, with what was not yet moved into its main file.
 * @param {string} from
 * @param {string} to
 */
async function copyOver(from, to) {
  await Promise.all(['-wal', '-shm'].map((part) => rm(`${to}${part}`, { force: true })));
  await copyFile(from, to);
  if (existsSync(`${from}-wal`)) {
    await copyFile(`${from}-wal`, `${to}-wal`);
  }
}

/**
 * Starts a server with the project `widgets`, its admin `alice` and its member `bob`.
 * @param {string} binary the path of the built `yw-server`
 * @param {Readonly<Record<string, string>>} [settings] what else its environment says
 * @returns {Promise<RunningServer>}
 */
export async function startServer(binary, settings = {}) {
  const scratch = await mkdtemp(join(tmpdir(), 'yw-e2e-'));
  const env = { YW_DATABASE: join(scratch, 'yw.db'), HOME: scratch };
  try {
    const init = await run(
      binary,
      ['admin', 'init', '--project', PROJECT, '--admin', 'alice', '--name', 'Alice Example'],
      { env },
    );
    const serve = () => {
      const child = spawn(binary, ['serve'], {
        env: { ...env, YW_LISTEN: '127.0.0.1:0', ...settings },
        stdio: ['ignore', 'pipe', 'ignore'],
      });
      return { child, gone: once(child, 'exit') };
    };
    let running = serve();
    const kill = async () => {
      running.child.kill('SIGKILL');
      await running.gone;
    };
    const stop = async () => {
      // Outright, as nothing of the database is kept; and waited for, as a server that still runs
      // can write a file into the folder while that is being removed.
      await kill();
      await rm(scratch, { recursive: true, force: true });
    };
    try {
      const address = await listeningAddress(running.child);
      const member = await run(
        binary,
        ['admin', 'member', 'add', 'bob', '--project', PROJECT, '--name', 'Bob Example'],
        { env },
      );
      /** @type {RunningServer} */
      const server = {
        url: `http://${address}`,
        adminToken: tokenOf(init.stdout),
        memberToken: tokenOf(member.stdout),
        database: env.YW_DATABASE,
        kill,
        startAgain: async () => {
          running = serve();
          server.url = `http://${await listeningAddress(running.child)}`;
        },
        copyDatabase: (copy) => copyOver(env.YW_DATABASE, join(scratch, copy)),
        restoreDatabase: (copy) => copyOver(join(scratch, copy), env.YW_DATABASE),
        stop,
      };
      return server;
    } catch (error) {
      await stop();
      throw error;
    }
  } catch (error) {
    await rm(scratch, { recursive: true, force: true });
    throw error;
  }
}
