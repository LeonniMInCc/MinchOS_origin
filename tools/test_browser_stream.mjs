// Exercise the actual CDP data handler with every UTF-8 split boundary.
// Extract its registration block to avoid launching Chromium in a unit test.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {PassThrough} from 'node:stream';
import {runInNewContext} from 'node:vm';

const source = readFileSync(new URL('./browser-ch15.mjs', import.meta.url), 'utf8');
const start = source.indexOf('chromium.stdio[4]', source.indexOf("chromium.on('exit'"));
const end = source.indexOf('\nfunction cdp(', start);
assert(start >= 0 && end > start, 'CDP registration block not found');
const registration = source.slice(start, end);
const expected = {value: '中文🙂 / 折叠空闲'};
const wire = Buffer.from(JSON.stringify({id: 1, result: expected}) + '\0');
let checked = 0;
for (let split = 1; split < wire.length; split++) {
  const stream = new PassThrough();
  let actual;
  const pending = new Map([[1, {resolve: value => { actual = value; },
    reject: error => { throw error; }, timer: undefined}]]);
  runInNewContext(registration, {chromium: {stdio: {4: stream}}, pending,
    buffer: '', clearTimeout, JSON, finishedDownload: null, requests: []});
  stream.write(wire.subarray(0, split));
  stream.end(wire.subarray(split));
  assert.deepEqual(actual, expected, 'UTF-8 split at byte ' + split);
  assert.equal(pending.size, 0);
  checked++;
}
console.log('CDP UTF-8 split boundaries PASS: ' + checked);
