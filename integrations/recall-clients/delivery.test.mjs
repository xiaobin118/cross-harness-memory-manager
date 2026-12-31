import assert from 'node:assert/strict';
import test from 'node:test';
import {verifyDelivery} from './delivery.mjs';

test('current values override a previous retry policy and a second failure stays rejected',async () => {
  const prior = {actual:{retries:4,delay_ms:750}};
  const now = {actual:{retries:3,delay_ms:2000}};
  const check = value => value.retries === 3 && value.delay_ms === 2000 ? null : 'use current settings';
  for (const [next,status] of [[now,'accepted'],[prior,'mismatch'],[{error:'timeout'},'failed']]) {
    const result = await verifyDelivery(() => prior,check,reason => {
      assert.equal(reason,'use current settings');
      return next;
    });
    assert.deepEqual(result,{status,attempts:[prior,next]});
  }
  assert.equal((await verifyDelivery(() => prior,check)).status,'mismatch');
});

test('no retries for errors, missing artifacts or accepted initial delivery',async () => {
  for (const value of [null,{}, {error:'invalid',actual:42}]) {
    assert.equal((await verifyDelivery(() => value,assert.fail,assert.fail)).status,'failed');
  }
  const result = await verifyDelivery(() => ({actual:42}),n => n === 42 ? null : 'retry',assert.fail);
  assert.equal(result.status,'accepted');
  await assert.rejects(verifyDelivery(() => ({actual:42}),() => undefined),TypeError);
});
