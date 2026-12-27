// @ts-check
/**
 * Bundles Preact, at the version `package.json` pins, into `web/src/preact.js`: one module with no
 * import, its licence at the top. The server embeds the files of `web/src` as they are and is built
 * without Node, so the bundle is committed; CI builds it again and refuses one that differs.
 */

import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';

import { record, text } from '../src/shape.js';

const here = (/** @type {string} */ path) => fileURLToPath(new URL(path, import.meta.url));

const manifest = record(JSON.parse(await readFile(here('../node_modules/preact/package.json'), 'utf8')), 'package.json');
const version = text(manifest.version, 'package.json version');
const licence = (await readFile(here('../node_modules/preact/LICENSE'), 'utf8')).trim();

await build({
  entryPoints: [here('preact.entry.js')],
  outfile: here('../src/preact.js'),
  bundle: true,
  minify: true,
  format: 'esm',
  target: 'es2022',
  legalComments: 'none',
  banner: { js: `/*!\nPreact ${version}, bundled by web/vendor/build.js.\n\n${licence}\n*/` },
});
