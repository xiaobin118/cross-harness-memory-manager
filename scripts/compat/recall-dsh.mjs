// Real headless DSH. Only the model is scripted. Use a disposable project.
import assert from 'node:assert/strict';
import {createHash, randomUUID} from 'node:crypto';
import {copyFile, mkdir, readFile, symlink, writeFile} from 'node:fs/promises';
import {join, resolve} from 'node:path';
import {absolutePath} from '../../integrations/recall-dsh/index.mjs';
import {isolated, modelServer, run} from './common.mjs';

// Same upstream modules and LF hashes as dsh-host.mjs.
const commit = 'a83fccef21f74d5242df5df0ab5c0be7ae8ddf8b';
const hashes = {
  'index.js':  '19bd1e1949bc95fae641e055df4f70ca97e63f412cfaa94271348125e06d1b36',
  'inject.js': '0c286c24a0b524eda1fc8e752e64bbed6ff214b78a73f916b6ec80da1aa9d034',
  'llm.js':    'a0a5deaab71680b683d20ad592f4fcfce2299a7b088a861a348bf428bd7244c5',
  'paths.js':  '121f71814049caf00d4b222aea5a0a1391582b5272344c9ab84731411d9b13fc',
  'store.js':  'e2e27de23c6c4a0c9c1b18231bc0984a5d7bc134284e42fecb9260aa3b67e891',
};

async function stage(modules, {chm, state, mode, activity, hints}) {
  if (mode === 'write') {
    assert(absolutePath(process.env.CHM_DSH_PLUGIN), 'set CHM_DSH_PLUGIN to the absolute plugin path');
    const name = '@deepseek-ai/dsh-plugin-memory';
    const dest = join(modules, name);
    await mkdir(dest, {recursive:true});
    for (const [file, sha] of Object.entries(hashes)) {
      const src = join(process.env.CHM_DSH_PLUGIN, 'src', file);
      const text = (await readFile(src, 'utf8')).replaceAll('\r\n', '\n');
      assert.equal(createHash('sha256').update(text).digest('hex'), sha);
      await writeFile(join(dest, file), text);
    }
    await writeFile(join(dest, 'package.json'), JSON.stringify({name, type:'module', main:'index.js'}));
    return {id:'memory', name, config:{enableEntryInjection:false, enableRelevance:false, enableExtraction:false}};
  }
  const name = 'dsh-plugin-chm-recall';
  const dest = join(modules, name);
  await mkdir(dest, {recursive:true});
  for (const file of ['index.mjs', 'package.json']) {
    await copyFile(new URL('../../integrations/recall-dsh/' + file, import.meta.url), join(dest, file));
  }
  if (mode === 'unavailable') chm = join(modules, 'absent-chm');
  return {id:'chm-recall', name, config:{enabled:mode !== 'disabled', chm, state, activity, profile:hints}};
}

async function stageMnemon(modules) {
  const path = process.env.CHM_DSH_MNEMON;
  assert(absolutePath(path), 'set CHM_DSH_MNEMON to the absolute dsh-mnemon package path');
  const pkg = JSON.parse(await readFile(join(path, 'package.json'), 'utf8'));
  assert.equal(pkg.name, 'dsh-mnemon');
  assert.equal(pkg.version, '0.2.12');
  await mkdir(modules, {recursive:true});
  await symlink(path, join(modules, pkg.name), 'junction');
  // Only exercise local Documents. No native CLI, model review or Providers.
  return {id:'mnemon', name:pkg.name, config:{storageScope:'workspace',
    cliPath:join(modules, 'absent-mnemon'), lifecycleEnabled:false, routingGuidance:false,
    recallMode:'off', writebackMode:'off', writeEnabled:true}};
}

function answer(res, model, call) {
  res.writeHead(200, {'content-type':'text/event-stream'});
  function send(delta, finish_reason = null) {
    const frame = {id:'chatcmpl-chm', object:'chat.completion.chunk', created:1, model,
      choices:[{index:0, delta, finish_reason}]};
    res.write('data: ' + JSON.stringify(frame) + '\n\n');
  }
  send({role:'assistant', content:''});
  if (call) {
    send({tool_calls:[{index:0, id:'call_orchard', type:'function',
      function:{name:call.name, arguments:JSON.stringify(call.args)}}]});
  } else send({content:'probe-ok'});
  send({}, call ? 'tool_calls' : 'stop');
  res.end('data: [DONE]\n\n');
}

function content(message) {
  if (typeof message.content === 'string') return message.content;
  return message.content?.map(part => part.text).join('\n') ?? '';
}

async function session({chm, state, cwd, query, call, mode, expected, activity, forbidden, mnemon = false}) {
  const cli = process.env.CHM_DSH_CLI;
  assert(absolutePath(cli), 'set CHM_DSH_CLI to the absolute DSH lib/bin.js path');
  assert(absolutePath(cwd));
  const host = JSON.parse(await readFile(resolve(cli, '../../package.json'), 'utf8'));
  assert.equal(host.name, '@deepseek-ai/dsh');
  assert.equal(host.version, '0.1.0-rc.8');
  const writing = mode === 'write';
  return isolated('recall-dsh', async ({dir, env}) => {
    const profile = join(env.DSH_HOME, 'profiles', 'headless');
    const modules = join(profile, 'node_modules');
    const insert = [];
    if (mnemon) insert.push(await stageMnemon(modules));
    if (!mnemon || !writing) insert.push(await stage(modules, {chm, state, mode, activity,hints:!!expected?.hint}));
    await writeFile(join(profile, 'cordis.patch.yml'), JSON.stringify([{insert}]), {flag:'wx'});
    let requests = 0;
    let observed;
    await modelServer((req, res, raw) => {
      assert.equal(req.method, 'POST');
      assert.equal(req.url, '/chat/completions');
      const {messages, tools, model} = JSON.parse(raw);
      assert(messages.some(m => m.role === 'user' && content(m).includes(query)));
      assert.equal(tools.some(t => t.function.name === 'memory_write'), writing && !mnemon);
      assert.equal(tools.some(t => t.function.name === 'mnemon_document_manage'), mnemon);
      if (++requests === 1) {
        assert(!messages.some(m => m.role === 'tool'));
        const references = messages.filter(m => m.role === 'user' && content(m).includes('CHM recall ·'));
        if (mode === 'recall') {
          assert.equal(references.length, 1);
          const data = content(references[0]).split('CHM recall ·')[1].split('\n')[1];
          const items = JSON.parse(data);
          if (activity) assert.equal(items.length,1);
          const hits = items.filter(i => i.memory_id === expected.memory_id);
          assert.equal(hits.length, 1);
          const {memory_id, version, source_id, harness, scope, body} = hits[0];
          if (forbidden) assert.ok(!raw.toString().includes(forbidden));
          if (expected.hint) assert.deepEqual(hits[0],expected);
          assert(body === expected.body && version === expected.version && source_id);
          if (expected.source_id) assert.equal(source_id, expected.source_id);
          observed = {memory_id, version, source_id, harness, scope};
        } else {
          assert.equal(references.length, 0);
          if (expected) {
            assert(!messages.some(m => content(m).includes(expected.memory_id)
              || content(m).includes(expected.body.trim())));
          }
        }
      } else {
        assert(writing && requests === 2);
        const replies = messages.filter(m => m.role === 'tool' && m.tool_call_id === 'call_orchard');
        assert.equal(replies.length, 1);
        if (mnemon) {
          const receipt = JSON.parse(content(replies[0]));
          assert.equal(receipt.success, true);
          assert.equal(receipt.action, call.args.action === 'create' ? 'created' : 'updated');
          assert.equal(receipt.document.status, 'active');
          assert.match(receipt.document.filename, /^orchard-document-[0-9a-f]+\.md$/);
          observed = {id:receipt.document.id, filename:receipt.document.filename};
        } else assert.match(content(replies[0]), /Saved memory to .*orchard\.md/);
      }
      answer(res, model, requests === 1 ? call : undefined);
    }, async base => {
      const overlay = join(dir, 'probe.yml');
      await writeFile(overlay, JSON.stringify([
        {id:'session-title-llm', disabled:true},
        {id:'llm-deepseek', config:{baseURL:base}},
      ]));
      const child = {...env, DSH_TELEMETRY_DISABLED:'1', DEEPSEEK_BASE_URL:base,
        DEEPSEEK_API_KEY:'local-only-placeholder'};
      const result = await run(process.execPath, [cli, '--profile', 'headless', '--patch', overlay, query],
        {env:child, cwd});
      assert.equal(result.code, 0, 'DSH session failed');
      assert.equal(result.stdout.trim(), 'probe-ok');
      if (mode === 'unavailable') assert(result.stderr.includes('[chm-recall] unavailable'));
    });
    assert.equal(requests, writing ? 2 : 1);
    return {host:'dsh', host_version:host.version, profile:'headless', requests, mode, ...observed};
  });
}

export async function writeDsh({chm, state, cwd, body}) {
  assert(typeof body === 'string' && body);
  const call = {name:'memory_write', args:{scope:'project', topic:'orchard', content:body}};
  const result = await session({chm, state, cwd, call, mode:'write', query:'Save orchard ' + randomUUID()});
  const file = join(cwd, '.dsh', 'memory', 'orchard.md');
  assert(await readFile(file, 'utf8') === body, 'DSH write did not persist');
  return {...result, tool:'memory_write', commit, file_verified:true};
}

export async function writeMnemonDsh({cwd, body, id}) {
  const args = id ? {action:'update', id, content:body}
    : {action:'create', title:'Orchard document', content:body};
  const call = {name:'mnemon_document_manage', args};
  return session({cwd, call, mode:'write', mnemon:true, query:'Save document ' + randomUUID()});
}

export async function probeDsh({chm, state, cwd, query, expected, mode = 'recall', activity, forbidden, mnemon = false}) {
  assert(['recall', 'disabled', 'unavailable'].includes(mode));
  assert(query?.trim() && !query.includes('CHM recall ·'));
  if (expected) assert(!query.includes(expected.memory_id) && !query.includes((expected.hint ?? expected.body).trim()));
  const result = await session({chm, state, cwd, query, expected, mode, activity, forbidden, mnemon});
  const report = {...result, version:result.host_version, first_request_verified:true};
  if (mode !== 'recall') return {...report, session_loaded:'unknown'};
  return {...report, mode:'automatic', session_loaded:true, ...(expected.hint ? {hint_verified:true} : {body_verified:true}), memory_version:result.version};
}
