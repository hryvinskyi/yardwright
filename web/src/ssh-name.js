// @ts-check
/**
 * The name by which a computer is reached over SSH, as a person types it after `ssh`: a host, with a user
 * before `@` and a port after `:` where they are needed. The name goes into the addresses of editors and into
 * a command, so it holds only signs that mean nothing in either. An IPv6 address, which is written in square
 * brackets, takes a name in `~/.ssh/config` instead.
 */

/**
 * @typedef {object} SshName
 * @property {string} login the host, with the user where one is named
 * @property {number | null} port `null` for the one that `ssh` takes by itself
 */

const NAME = /^((?:[a-z0-9_][a-z0-9._-]*@)?[a-z0-9_][a-z0-9._-]*)(?::([1-9][0-9]{0,4}))?$/i;

const LONGEST = 255;

const LAST_PORT = 65_535;

/** @param {string} text @returns {SshName | null} `null` for what is no such name */
export function readSshName(text) {
  const [, login, digits] = (text.length <= LONGEST ? NAME.exec(text) : null) ?? [];
  if (login === undefined) {
    return null;
  }
  const port = digits === undefined ? null : Number(digits);
  return port !== null && port > LAST_PORT ? null : { login, port };
}

/** The name as it was typed. @param {SshName} name */
export const sshText = ({ login, port }) => (port === null ? login : `${login}:${port}`);

/** What a terminal reaches the computer with. @param {SshName} name */
export const sshCommand = ({ login, port }) => (port === null ? `ssh ${login}` : `ssh -p ${port} ${login}`);
