// @ts-check
/**
 * The seal over what the page and a machine of the same member write to each other, so that whoever
 * carries it between them neither reads nor changes it. The machine shows a code and the person types
 * it into the page; both derive one key of it and of the checkout, with HKDF-SHA-256, and seal with
 * AES-256-GCM. A sealed text is base64url without padding over the nonce, the ciphertext and the tag.
 * What it was sealed for is authenticated with it: an ask of the page for a checkout, or the machine's
 * answer to one ask. The machine does the same in its own language, so any change here has to be made
 * there as well.
 */

/** @typedef {Uint8Array<ArrayBuffer>} Bytes */

/**
 * The seal of one code and one checkout. An ask's number is 32 lowercase hexadecimal characters. What
 * does not open is `null`, and why is not told.
 * @typedef {{
 *   sealAsk: (body: Bytes) => Promise<{ number: string, sealed: string }>,
 *   openAsk: (sealed: string) => Promise<{ number: string, body: Bytes } | null>,
 *   sealAnswer: (number: string, body: Bytes) => Promise<string>,
 *   openAnswer: (number: string, sealed: string) => Promise<Bytes | null>,
 * }} Seal
 */

/** 16 signs without `0`, `1`, `I` and `O`, which are read for one another. */
const CODE = /^[2-9A-HJ-NP-Z]{16}$/;
/** What a key is derived for, so that the same code gives another key to any other use. */
const KEY_INFO = 'yw commands from the browser, 1';
const NUMBER_BYTES = 16;
const NONCE_BYTES = 12;
const TAG_BYTES = 16;

/** @param {string} text */
const ascii = (text) => new TextEncoder().encode(text);

/** @param {Bytes} bytes */
const hexOf = (bytes) => Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('');

/** @param {...Bytes} parts */
function joined(...parts) {
  const all = new Uint8Array(parts.reduce((length, part) => length + part.length, 0));
  let at = 0;
  for (const part of parts) {
    all.set(part, at);
    at += part.length;
  }
  return all;
}

/** @param {Bytes} bytes */
const textOf = (bytes) => btoa(Array.from(bytes, (byte) => String.fromCharCode(byte)).join(''))
  .replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '');

/**
 * The bytes a text was made of by `textOf`; `null` for any other text, so that the same bytes are
 * never spelled in two ways.
 * @param {string} text
 */
function bytesOfText(text) {
  if (!/^[A-Za-z0-9_-]*$/.test(text) || text.length % 4 === 1) {
    return null;
  }
  const bytes = Uint8Array.from(atob(text.replaceAll('-', '+').replaceAll('_', '/')), (sign) => sign.charCodeAt(0));
  return textOf(bytes) === text ? bytes : null;
}

/**
 * @param {{ subtle: SubtleCrypto, random: (bytes: Bytes) => Bytes }} deps `random` fills the bytes it
 *   is given, each time anew, and answers them
 */
export function sealing({ subtle, random }) {
  /**
   * @param {CryptoKey} key
   * @param {string} purpose
   * @param {Bytes} plain
   */
  async function seal(key, purpose, plain) {
    const iv = random(new Uint8Array(NONCE_BYTES));
    const text = await subtle.encrypt({ name: 'AES-GCM', iv, additionalData: ascii(purpose) }, key, plain);
    return textOf(joined(iv, new Uint8Array(text)));
  }

  /**
   * @param {CryptoKey} key
   * @param {string} purpose
   * @param {string} sealed
   */
  async function unseal(key, purpose, sealed) {
    const bytes = bytesOfText(sealed);
    if (bytes === null || bytes.length < NONCE_BYTES + TAG_BYTES) {
      return null;
    }
    const iv = bytes.slice(0, NONCE_BYTES);
    try {
      return new Uint8Array(await subtle.decrypt({ name: 'AES-GCM', iv, additionalData: ascii(purpose) }, key, bytes.slice(NONCE_BYTES)));
    } catch (error) {
      // The one name under which a browser says that the tag does not fit.
      if (error instanceof Error && error.name === 'OperationError') {
        return null;
      }
      throw error;
    }
  }

  return {
    /**
     * The signs of a code as a person types it, with spaces and `-` anywhere, in capitals or not;
     * `null` when it is not a code.
     * @param {string} text
     * @returns {string | null}
     */
    codeOf(text) {
      // Only a to z: `toUpperCase` on the whole text would make signs of the alphabet of other letters.
      const signs = text.replace(/[ -]/g, '').replace(/[a-z]/g, (letter) => letter.toUpperCase());
      return CODE.test(signs) ? signs : null;
    },

    /**
     * The seal of a code for a checkout.
     * @param {string} code its signs, as `codeOf` answers them
     * @param {string} checkout
     * @returns {Promise<Seal>}
     */
    async open(code, checkout) {
      const secret = await subtle.importKey('raw', ascii(code), 'HKDF', false, ['deriveKey']);
      const derivation = { name: 'HKDF', hash: 'SHA-256', salt: ascii(checkout), info: ascii(KEY_INFO) };
      const key = await subtle.deriveKey(derivation, secret, { name: 'AES-GCM', length: 256 }, false, ['encrypt', 'decrypt']);
      const ofAsk = `ask\n${checkout}`;
      const ofAnswer = (/** @type {string} */ number) => `answer\n${checkout}\n${number}`;
      return {
        async sealAsk(body) {
          const number = random(new Uint8Array(NUMBER_BYTES));
          return { number: hexOf(number), sealed: await seal(key, ofAsk, joined(number, body)) };
        },
        async openAsk(sealed) {
          const plain = await unseal(key, ofAsk, sealed);
          return plain === null || plain.length < NUMBER_BYTES
            ? null
            : { number: hexOf(plain.slice(0, NUMBER_BYTES)), body: plain.slice(NUMBER_BYTES) };
        },
        sealAnswer: (number, body) => seal(key, ofAnswer(number), body),
        openAnswer: (number, sealed) => unseal(key, ofAnswer(number), sealed),
      };
    },
  };
}
