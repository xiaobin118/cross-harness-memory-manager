// Opt-in DSH + Mnemon integration, entirely synthetic. See docs/recall-dsh.md.
import assert from 'node:assert/strict';
import {randomBytes, randomUUID} from 'node:crypto';
import {mkdir, readFile, writeFile} from 'node:fs/promises';
import {join, resolve} from 'node:path';
import {parseArgs} from 'node:util';
import {isolated, run} from './common.mjs';
import {probeClients} from './recall-clients.mjs';
import {probeDsh, writeMnemonDsh} from './recall-dsh.mjs';

let stage = 'configuration';

async function verify(chm, {dir, env, project:cwd}, allHosts) {
  if (allHosts) await mkdir(join(cwd, '.git'));
  const state = join(dir, 'state');
  const root = join(cwd, '.mnemon', 'documents', 'active');
  const key = randomBytes(32);
  async function cli(args, input = '') {
    const result = await run(chm, ['--state-dir', state, '--json', 'memory', ...args,
      '--project', 'demo'], {env, cwd, input});
    assert.equal(result.code, 0);
    const data = JSON.parse(result.stdout);
    assert.equal(data.schema_version, 1);
    return data;
  }
  async function capture() {
    assert.deepEqual((await cli(['scan', '--key-stdin'], key)).gaps, []);
    const {items} = await cli(['load-status']);
    assert.equal(items.length, 1);
    const item = items[0];
    assert(item.accepts_evidence && item.harness === 'dsh');
    assert.equal(item.file_published, 'unknown');
    assert.equal(item.session_loaded, 'unknown');
    assert.equal(item.tool_read, 'unknown');
    const {memory_id, source_id, version, binding_position} = item;
    return {memory_id, source_id, version, binding_position};
  }
  let document, first;
  const rounds = [];
  const controls = {};
  for (const version of [1, 2]) {
    stage = 'mnemon-write-' + version;
    const body = 'Orchard ' + randomUUID();
    const writer = await writeMnemonDsh({cwd, body, id:document?.id});
    if (!document) {
      document = writer;
      await cli(['root', 'add', '--harness', 'dsh', '--path', root]);
      await writeFile(join(state, 'recall.json'), JSON.stringify({schema_version:1,
        projects:[{cwd, project:'demo'}], global:[]}), {flag:'wx'});
    }
    assert.equal(writer.id, document.id);
    assert.equal(writer.filename, document.filename);
    const path = join(root, document.filename);
    const markdown = await readFile(path, 'utf8');
    assert(markdown.includes(body));
    stage = 'mnemon-capture-' + version;
    const pin = await capture();
    first ??= pin;
    assert.equal(pin.memory_id, first.memory_id);
    assert.equal(pin.source_id, first.source_id);
    assert.equal(pin.version, version);
    stage = 'mnemon-recall-' + version;
    const options = {chm, state, cwd, query:'orchard', mnemon:true,
      expected:{...pin, harness:'dsh', scope:'project', body:markdown.replaceAll('\r\n', '\n')}};
    async function read(mode) {
      const args = {...options, mode};
      const dsh = await probeDsh(args);
      return allHosts ? {dsh, ...await probeClients(args)} : {dsh};
    }
    if (version === 1) {
      for (const mode of ['disabled', 'unavailable']) {
        stage = 'mnemon-' + mode;
        controls[mode] = await read(mode);
        for (const host of Object.values(controls[mode])) assert.equal(host.session_loaded, 'unknown');
      }
    }
    stage = 'mnemon-read-' + version;
    const hosts = await read('recall');
    for (const reader of Object.values(hosts)) {
      assert.equal(reader.harness, 'dsh');
      assert.equal(reader.scope, 'project');
      assert.equal(reader.memory_id, pin.memory_id);
      assert.equal(reader.source_id, pin.source_id);
      assert.equal(reader.memory_version, version);
      assert(reader.first_request_verified && reader.body_verified);
    }
    stage = 'mnemon-verify-' + version;
    assert(await readFile(path, 'utf8') === markdown);
    assert.deepEqual(await capture(), pin);
    const report = {schema_version:1, observations:[{...pin, kind:'session-loaded'}]};
    const {items:[status]} = await cli(['load-status', '--evidence-stdin'], JSON.stringify(report));
    assert.equal(status.session_loaded, 'reported');
    assert.equal(status.file_published, 'unknown');
    assert.equal(status.tool_read, 'unknown');
    assert.deepEqual((await cli(['evidence', 'list'])).items, []);
    rounds.push({version, write_requests:writer.requests, hosts,
      transient_load_status:{session_loaded:status.session_loaded, file_published:status.file_published,
        tool_read:status.tool_read, recorded_sessions:status.recorded_sessions}});
  }
  return {schema_version:1, platform:process.platform, arch:process.arch, node:process.version,
    synthetic:true, provider:'loopback mock', writer:'dsh', host_version:document.host_version,
    profile:'headless', mnemon:'0.2.12', write_tool:'mnemon_document_manage',
    stable_ids:true, rescan_stable:true, rounds, controls, passed:true};
}

try {
  const {values, positionals} = parseArgs({allowPositionals:true, options:{'all-hosts':{type:'boolean'}}});
  assert.equal(positionals.length, 1);
  const chm = resolve(positionals[0]);
  const result = await isolated('recall-mnemon', paths => verify(chm, paths, values['all-hosts']));
  console.log(JSON.stringify(result, null, 2));
} catch {
  console.error(JSON.stringify({host:'dsh', stage, passed:false}));
  process.exitCode = 1;
}
