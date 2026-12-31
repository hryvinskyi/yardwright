// @ts-check
/**
 * The names of pull requests: `#14` for one of the repository at hand, `acme/web#14` or the address on
 * GitHub for one of any repository. Pure.
 */

/** The short name of a pull request, such as `#14`. @param {string} pr its full name */
export const shortNameOf = (pr) => pr.slice(pr.lastIndexOf('#'));

/** What a name says: the number, and the path of the repository on its forge where the name has it. @typedef {{ number: number, path: string | null }} PullName */

const SHORT = /^(?:#|([\w.-]+(?:\/[\w.-]+)+)#)?([1-9]\d*)$/;
const ADDRESS = /^(?:https:\/\/)?github\.com\/([\w.-]+\/[\w.-]+)\/pull\/([1-9]\d*)(?:[/?#].*)?$/;

/**
 * The pull request that a text names, as a machine reads it; `null` when it names none.
 * @param {string} text
 * @returns {PullName | null}
 */
export function pullNamed(text) {
  const named = text.trim();
  const [, path, number] = SHORT.exec(named) ?? ADDRESS.exec(named) ?? [];
  return number === undefined ? null : { number: Number(number), path: path ?? null };
}
