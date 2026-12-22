import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { test } from 'node:test';
import * as sdk from '@stellar/stellar-sdk';
import { client, countdown, formatAmount, newEntries } from '../chain.js';
import { check, post } from '../watch.mjs';

const entry = { id: 3n, remaining: 280_000_000n, recipient: 'GABC', ready_at: 1060n };

test('amounts and countdowns are readable', () => {
  assert.equal(formatAmount(280_000_000n), '28');
  assert.equal(formatAmount(5n), '0.0000005');
  assert.equal(countdown(1060n, 1000), '1m 0s');
  assert.equal(countdown(4700n, 1000), '1h 1m 40s');
  assert.equal(countdown(1060n, 1060), 'ready to settle');
});

test('only unseen entries are new', () => {
  assert.deepEqual(newEntries(new Set(['3']), [entry]), []);
  assert.deepEqual(newEntries(new Set(), [entry]), [entry]);
});

test('each queued entry is alerted once, and again if delivery failed', async () => {
  const seen = new Set();
  const sent = [];
  const snapshot = async () => ({ pending: [entry] });
  await assert.rejects(check(snapshot, seen, async () => Promise.reject(new Error('down')), 1000));
  await check(snapshot, seen, async (text) => sent.push(text), 1000);
  await check(snapshot, seen, async (text) => sent.push(text), 1000);
  assert.equal(sent.length, 1);
  assert.match(sent[0], /#3: 28 units to GABC, 1m 0s/);
});

test('the webhook receives the alert and a bad answer is an error', async () => {
  const bodies = [];
  const server = createServer((request, response) => {
    let body = '';
    request.on('data', (chunk) => (body += chunk));
    request.on('end', () => {
      bodies.push(JSON.parse(body));
      response.writeHead(bodies.length === 1 ? 204 : 500).end();
    });
  });
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  const url = `http://127.0.0.1:${server.address().port}/`;
  try {
    await post(url, 'queued');
    await assert.rejects(post(url, 'again'), /500/);
    assert.deepEqual(bodies[0], { text: 'queued', content: 'queued' });
  } finally {
    server.close();
  }
});

test('the guard policy is encoded with sorted struct fields', () => {
  const token = sdk.Asset.native().contractId(sdk.Networks.TESTNET);
  const value = client(sdk).policy(token, 100n, 60, 60);
  assert.deepEqual(Object.keys(sdk.scValToNative(value)), ['cap', 'review_secs', 'token', 'window_secs']);
});
