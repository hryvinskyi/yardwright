// @ts-check
/** A mail server that takes every mail on a port of this computer and hands it to the case. */

import { once } from 'node:events';
import { createServer } from 'node:net';

import { SENDS_MAIL } from './server-process.js';

/** How long a mail may take to come, in milliseconds. */
const MAIL_TIMEOUT_MS = 10_000;

/** @typedef {{ to: string, text: string }} Mail */

/**
 * @typedef {object} MailServer
 * @property {Readonly<Record<string, string>>} settings those of a yw server that sends its mail here
 * @property {() => Promise<Mail>} next the first mail that no one took yet, once there is one
 * @property {() => Promise<void>} stop
 */

/** The text of a mail, whose lines the sender may have broken and whose signs it may have encoded. @param {string} data */
const textOf = (data) => {
  const [head = '', ...body] = data.split('\r\n\r\n');
  const raw = body.join('\n\n');
  if (!/^content-transfer-encoding: *quoted-printable/im.test(head)) {
    return raw;
  }
  const bytes = raw.replace(/=\r\n/g, '').replace(/=([0-9A-F]{2})/g, (_, hex) => String.fromCharCode(Number.parseInt(hex, 16)));
  return Buffer.from(bytes, 'latin1').toString('utf8');
};

/**
 * Speaks with one sender.
 * @param {import('node:net').Socket} socket
 * @param {(mail: Mail) => void} take
 */
function converse(socket, take) {
  let left = '';
  let to = '';
  let isData = false;
  /** @param {string} line */
  const say = (line) => socket.write(`${line}\r\n`);
  /** @param {string} line */
  const answer = (line) => {
    const [verb = ''] = line.toUpperCase().split(/[ :]/);
    if (verb === 'RCPT') {
      to = /<(.*)>/.exec(line)?.[1] ?? '';
    }
    isData = verb === 'DATA';
    say(isData ? '354 go on' : verb === 'QUIT' ? '221 bye' : '250 ok');
    if (verb === 'QUIT') {
      socket.end();
    }
  };
  socket.on('error', () => socket.destroy());
  socket.on('data', (chunk) => {
    left += chunk.toString('latin1');
    for (;;) {
      const end = isData ? '\r\n.\r\n' : '\r\n';
      const at = left.indexOf(end);
      if (at === -1) {
        return;
      }
      const said = left.slice(0, at);
      left = left.slice(at + end.length);
      if (isData) {
        isData = false;
        take({ to, text: textOf(said) });
        say('250 taken');
      } else {
        answer(said);
      }
    }
  });
  say('220 mail.example.com');
}

/** @returns {Promise<MailServer>} */
export async function startMailServer() {
  /** @type {Mail[]} */
  const mails = [];
  /** @type {((mail: Mail) => void)[]} */
  const waiting = [];
  const server = createServer((socket) => converse(socket, (mail) => {
    const waits = waiting.shift();
    if (waits === undefined) {
      mails.push(mail);
    } else {
      waits(mail);
    }
  }));
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const address = server.address();
  if (address === null || typeof address === 'string') {
    throw new Error('the mail server has no port');
  }
  return {
    settings: { ...SENDS_MAIL, YW_SMTP_PORT: String(address.port) },
    next: () => new Promise((resolve, reject) => {
      const mail = mails.shift();
      if (mail !== undefined) {
        resolve(mail);
        return;
      }
      const timer = setTimeout(() => reject(new Error('no mail came in time')), MAIL_TIMEOUT_MS);
      waiting.push((came) => {
        clearTimeout(timer);
        resolve(came);
      });
    }),
    stop: async () => {
      server.close();
      await once(server, 'close');
    },
  };
}
