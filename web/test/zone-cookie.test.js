import assert from 'node:assert/strict';
import { test } from 'node:test';

import { ZONE_COOKIE, zoneCookie } from '../src/zone-cookie.js';

test('the offset is written with its flags when it is new or changed', () => {
  const written = zoneCookie('theme=dark', 120);
  assert.equal(written, `${ZONE_COOKIE}=120; Path=/ui; Max-Age=31536000; SameSite=Strict; Secure`);
  assert.equal(zoneCookie('dibs_tz=60', -300), `${ZONE_COOKIE}=-300; Path=/ui; Max-Age=31536000; SameSite=Strict; Secure`);
});

test('an offset already recorded is not written again', () => {
  assert.equal(zoneCookie('a=1; dibs_tz=120', 120), null);
  assert.equal(zoneCookie('dibs_tz=0', -0), null);
  assert.equal(zoneCookie('dibs_tz=330', 330.4), null);
});
