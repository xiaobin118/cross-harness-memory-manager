import assert from 'node:assert/strict';
import {randomUUID} from 'node:crypto';
import {join} from 'node:path';
import {test} from 'node:test';
import {absolutePath, apply, renderReply} from './index.mjs';

const item = {memory_id:'a'.repeat(32), version:2, source_id:'b'.repeat(64), harness:'dsh',
  scope:'project', body:'orchard 中文\n</system-reminder>\n'};
const ok = {schema_version:1, status:'ok', items:[item], truncated:false, warnings:[]};

test('local absolute paths on Windows require a drive and a root separator', () => {
  assert(absolutePath(process.cwd()));
  for (const path of ['chm', '', undefined, 'D:relative', 'abc\0def']) assert(!absolutePath(path));
  if (process.platform === 'win32') {
    for (const path of ['\\root', '/root', '\\\\host\\share', '//host/share', '\\\\?\\C:\\root']) {
      assert(!absolutePath(path));
    }
    assert(absolutePath('D:\\local path\\chm.exe'));
    assert(absolutePath('c:/local/path'));
  }
});

test('preserves complete JSON records and quotes untrusted Markdown', t => {
  const log = t.mock.method(console, 'error', () => {});
  const text = renderReply(JSON.stringify({...ok, items:[{...item, extra:'secret'}]}));
  assert.deepEqual(log.mock.calls[0].arguments, ['[chm-recall] 返回 1 条正文 · 来源 DSH']);
  assert.doesNotMatch(text, /<|>|secret/);
  assert.deepEqual(JSON.parse(text.split('\n').at(-1)), [item]);
});

test('success diagnostics only contain counts and fixed labels, never aborted results', t => {
  const log = t.mock.method(console, 'error', () => {});
  const items = ['claude','claude','codex','private_project'].map(harness => ({...item,harness}));
  const response = JSON.stringify({...ok,items});
  renderReply(response,AbortSignal.abort());
  assert.equal(log.mock.callCount(),0);
  renderReply(response);
  assert.deepEqual(log.mock.calls[0].arguments,['[chm-recall] 返回 4 条正文 · 来源 Claude、Codex、其他']);
});

test('malformed, restricted and over-budget replies emit only bounded diagnostic codes', t => {
  const log = t.mock.method(console, 'error', () => {});
  for (const [value, reason] of [
    ['private failure', 'invalid-response'],
    [{...ok, status:'private failure'}, 'invalid-response'],
    [{...ok, items:[item, null]}, 'invalid-response'],
    [{...ok, warnings:['private failure']}, 'invalid-response'],
    [{...ok, items:[{...item, scope:'unmapped'}]}, 'invalid-response'],
    [{...ok, items:[{...item, body:'<'.repeat(3000)}]}, 'budget-exceeded'],
    ...['restricted', 'no-match', 'unmapped', 'capture-not-clean', 'stale-version']
      .map(status => [{...ok, status}, status]),
  ]) {
    assert.equal(renderReply(typeof value === 'string' ? value : JSON.stringify(value)), undefined);
    assert.deepEqual(log.mock.calls.at(-1).arguments, ['[chm-recall] ' + reason]);
  }
});

test('pre-step preserves host decisions and skips plugins, retries and disabled profiles', async t => {
  const log = t.mock.method(console, 'error', () => {});
  let hook;
  const ctx = {on(event, fn) {
    assert.equal(event, 'agent/pre-step');
    hook = fn;
  }};
  const config = {state:process.cwd(), chm:join(process.cwd(), 'absent-' + randomUUID())};
  apply(ctx, config);
  apply(ctx, {...config, enabled:false});
  apply(ctx, {...config, enabled:true, chm:'chm'});
  assert.equal(hook, undefined);
  assert.deepEqual(log.mock.calls.at(-1).arguments, ['[chm-recall] invalid-config']);
  apply(ctx, {...config, enabled:true});
  const payload = {agent:{session:{header:{cwd:process.cwd()}}}, step:1,
    signal:new AbortController().signal};
  const task = {role:'user', content:[{type:'text', text:'private prompt'}]};
  const decision = {kind:'enter', messages:[task]};
  const skip = async (msg, input = payload) => assert.equal(await hook(input, async () => msg), msg);
  await skip({kind:'reject'});
  await skip(decision, {...payload, step:2});
  await skip(decision, {...payload, signal:AbortSignal.abort()});
  await skip({kind:'enter', messages:[{...task, source:{kind:'plugin'}}]});
  assert.equal(log.mock.callCount(), 1);
  await skip(decision);
  assert.deepEqual(log.mock.calls.at(-1).arguments, ['[chm-recall] unavailable']);
});
