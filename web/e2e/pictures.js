// @ts-check
/**
 * Pictures as the machine of a run makes them: real PNG files, painted here, with what a story says of
 * each.
 */

import { createHash } from 'node:crypto';
import { crc32, deflateSync } from 'node:zlib';

/** What every PNG file begins with. */
const SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

/** Eight bits for each of red, green and blue. */
const COLOURS = [8, 2, 0, 0, 0];

/** @typedef {readonly [number, number, number]} Colour */
/** @typedef {{ named: import('./machine-api.js').NamedPicture, content: Buffer }} Picture */

/** @param {number} number */
const word = (number) => {
  const bytes = Buffer.alloc(4);
  bytes.writeUInt32BE(number);
  return bytes;
};

/** @param {string} type @param {Buffer} data */
const chunk = (type, data) => {
  const body = Buffer.concat([Buffer.from(type, 'latin1'), data]);
  return Buffer.concat([word(data.length), body, word(crc32(body))]);
};

/**
 * A picture whose lines are given, each of three bytes for a pixel.
 * @param {number} width
 * @param {number} height
 * @param {string} commit the commit it is said to show
 * @param {(y: number) => Buffer} line
 * @returns {Picture}
 */
function picture(width, height, commit, line) {
  const lines = Array.from({ length: height }, (_, y) => [Buffer.alloc(1), line(y)]).flat();
  const content = Buffer.concat([
    SIGNATURE,
    chunk('IHDR', Buffer.concat([word(width), word(height), Buffer.from(COLOURS)])),
    chunk('IDAT', deflateSync(Buffer.concat(lines))),
    chunk('IEND', Buffer.alloc(0)),
  ]);
  const sha256 = createHash('sha256').update(content).digest('hex');
  return { named: { sha256, width, height, size: content.length, commit }, content };
}

/**
 * A page with a bar of this colour at its top and rows under it, down to a bar of the same colour at its end.
 * @param {number} width
 * @param {number} height
 * @param {Colour} colour
 * @param {string} commit
 * @returns {Picture}
 */
export function pageShot(width, height, colour, commit) {
  const margin = Math.round(width / 12);
  /** @param {Colour} ink @param {number} from @param {number} to */
  const line = (ink, from, to) => Buffer.concat(Array.from({ length: width }, (_, x) => Buffer.from(x >= from && x < to ? ink : [250, 250, 252])));
  const bar = line(colour, 0, width);
  const text = [0.9, 0.55, 0.75].map((share) => line([188, 188, 200], margin, Math.round(width * share)));
  const blank = line(colour, 0, 0);
  return picture(width, height, commit, (y) => {
    if (y < 48 || y >= height - 48) {
      return bar;
    }
    return y % 32 < 12 ? text[Math.floor(y / 32) % text.length] ?? blank : blank;
  });
}
