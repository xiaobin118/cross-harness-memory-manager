// node scripts/compat/dsh-host.mjs <dsh/lib/bin.js> <plugin checkout> [chm]
import assert from 'node:assert/strict';
import {createHash, generateKeyPairSync, randomUUID, sign} from 'node:crypto';
import {mkdir, readFile, writeFile} from 'node:fs/promises';
import {join, resolve} from 'node:path';
import {isolated, run, modelServer} from './common.mjs';

const commit = 'a83fccef21f74d5242df5df0ab5c0be7ae8ddf8b';
// SHA-256 of the five reviewed modules at NattoCB/dsh-plugin-memory, LF endings.
const hashes = {
  'index.js':  '19bd1e1949bc95fae641e055df4f70ca97e63f412cfaa94271348125e06d1b36',
  'inject.js': '0c286c24a0b524eda1fc8e752e64bbed6ff214b78a73f916b6ec80da1aa9d034',
  'llm.js':    'a0a5deaab71680b683d20ad592f4fcfce2299a7b088a861a348bf428bd7244c5',
  'paths.js':  '121f71814049caf00d4b222aea5a0a1391582b5272344c9ab84731411d9b13fc',
  'store.js':  'e2e27de23c6c4a0c9c1b18231bc0984a5d7bc134284e42fecb9260aa3b67e891',
};

let stage = 'usage';
const pkg = '@deepseek-ai/dsh-plugin-memory';
async function stagePlugin(env, source) {
  const dest = join(env.DSH_HOME, 'profiles', 'headless', 'node_modules', pkg);
  await mkdir(dest, {recursive:true});
  for (const [name, sha] of Object.entries(hashes)) {
    const text = (await readFile(join(source,'src',name),'utf8')).replaceAll('\r\n','\n');
    assert.equal(createHash('sha256').update(text).digest('hex'),sha);
    await writeFile(join(dest,name),text);
  }
  // Resolve the peer dependencies through DSH's own profiles fallback.
  await writeFile(join(dest,'package.json'),JSON.stringify({name:pkg,type:'module',main:'index.js'}));
}

// Respond with at most one fixed tool call, never using request text as arguments.
function answer(res, model, requestRead) {
  res.writeHead(200,{'content-type':'text/event-stream'});
  function send(delta, finish_reason = null) {
    const chunk = {id:'chatcmpl-probe',object:'chat.completion.chunk',created:1,model,
      choices:[{index:0,delta,finish_reason}]};
    res.write('data: '+JSON.stringify(chunk)+'\n\n');
  }
  send({role:'assistant',content:''});
  if (requestRead) {
    const args = JSON.stringify({scope:'project',topic:'caching'});
    send({tool_calls:[{index:0,id:'call_a',type:'function',function:{name:'memory_read',arguments:args}}]});
  } else send({content:'probe-ok'});
  send({},requestRead ? 'tool_calls' : 'stop');
  res.end('data: [DONE]\n\n');
}

// Each reporter owns a different in-memory key. DSH and CHM never see a
// private key. The host observations are signed only after they are verified.
async function grant(cli, rootId, report) {
  const {publicKey,privateKey} = generateKeyPairSync('ed25519');
  const key = Buffer.from(publicKey.export({format:'jwk'}).x,'base64url').toString('hex');
  const {agent} = await cli(['agent','grant','--project','demo','--root',rootId,'--public-key',key]);
  const {agent_id} = agent;
  assert.match(agent_id,/^[0-9a-f]{32}$/);
  function frame(sequence = 1) {
    const payload = JSON.stringify({schema_version:1,project:'demo',agent_id,sequence,report});
    const signature = sign(null,Buffer.from('chm-evidence-v1\n'+payload),privateKey).toString('hex');
    return {payload,signature};
  }
  return {agent_id,frame};
}

// All CHM commands share exactly one temporary registry.
// Pin the revision before starting any host, so a later edit cannot earn credit.
async function track(chm, {dir,env,project}, root) {
  stage = 'register';
  const state = join(dir,'state');
  async function invoke(args, input = '') {
    const result = await run(chm,['--state-dir',state,'--json','memory',...args],{env,cwd:project,input});
    assert.equal(result.code,0);
    return result.stdout;
  }
  async function cli(args, input) {
    return JSON.parse(await invoke(args,input));
  }
  async function serve(...frames) {
    const input = frames.map(frame => JSON.stringify(frame)).join('\n')+'\n';
    const output = await invoke(['evidence','serve','--project','demo'],input);
    const replies = output.trimEnd().split(/\r?\n/).map(line => JSON.parse(line));
    assert.equal(replies.length,frames.length);
    for (const reply of replies) assert.equal(reply.schema_version,1);
    for (const {report} of sessions.values()) assert(!output.includes(report.session_id));
    for (const frame of frames) assert(!output.includes(frame.signature));
    return replies;
  }
  const {root:{id:rootId}} = await cli(['root','add','--harness','dsh','--project','demo','--path',root]);
  await cli(['scan']);
  const sessions = new Map();
  const producer = 'dsh-headless';
  async function history(...filter) {
    return (await cli(['evidence','list','--project','demo',...filter])).items;
  }
  async function status(kinds, transient, authenticatedOnly = false) {
    const args = ['load-status','--project','demo'];
    if (transient) args.push('--evidence-stdin');
    if (authenticatedOnly) args.push('--authenticated-only');
    const {items} = await cli(args,transient);
    assert.equal(items.length,1);
    const item = items[0];
    assert.equal(item.harness,'dsh');
    assert.equal(item.accepts_evidence,true);
    assert.equal(item.file_published,'unknown');
    assert.equal(item.recorded_sessions,transient ? 0 : kinds.size);
    assert.equal(item.authenticated_sessions,authenticatedOnly ? kinds.size : 0);
    assert.equal(item.session_loaded,kinds.has('session-loaded') ? 'reported' : 'unknown');
    assert.equal(item.tool_read,kinds.has('tool-read') ? 'reported' : 'unknown');
    const {memory_id,source_id,version,binding_position} = item;
    return {memory_id,source_id,version,binding_position};
  }
  const pinned = await status(sessions);
  assert.equal(pinned.version,1);
  async function record(session_id, observed) {
    stage = 'evidence-check';
    await cli(['scan']);
    assert.deepEqual(await status(sessions),pinned);
    const observations = [];
    if (observed.topicLoaded) observations.push({...pinned,kind:'session-loaded'});
    if (observed.toolRead) observations.push({...pinned,kind:'tool-read'});
    if (!observations.length) {
      assert.deepEqual(await history(),[]);
      return;
    }
    assert.equal(observations.length,1);
    const {kind} = observations[0];
    // M4's transient report must not write a durable row.
    if (!sessions.size) {
      await status(new Set([kind]),JSON.stringify({schema_version:1,observations}));
      assert.deepEqual(await history(),[]);
      await status(sessions);
    }
    stage = 'evidence-record';
    const args = ['evidence','record','--project','demo'];
    const report = {schema_version:1,producer,session_id,observations};
    const input = JSON.stringify(report);
    const {receipt} = await cli(args,input);
    assert.equal(receipt.inserted,1);
    assert.match(receipt.session_ref,/^[0-9a-f]{64}$/);
    assert(!JSON.stringify(receipt).includes(session_id));
    const retry = await cli(args,input);
    assert.equal(retry.receipt.inserted,0);
    assert.equal(retry.receipt.session_ref,receipt.session_ref);
    sessions.set(kind,{ref:receipt.session_ref,report});
    stage = 'evidence-list';
    const rows = await history('--session',receipt.session_ref);
    assert.equal(rows.length,1);
    const expected = {...pinned,kind,producer,session_ref:receipt.session_ref,current:true};
    for (const [field,value] of Object.entries(expected)) assert.equal(rows[0][field],value);
    assert(!JSON.stringify(rows).includes(session_id));
    assert.equal((await history()).length,sessions.size);
    assert.deepEqual(await status(sessions),pinned);
  }
  async function authenticate() {
    stage = 'agent-control';
    const loaded = sessions.get('session-loaded');
    const read = sessions.get('tool-read');
    assert.notEqual(loaded.ref,read.ref);
    // Do not count the same observation through two different trust paths.
    await status(new Set(),undefined,true);
    for (const {ref} of sessions.values()) {
      const {receipt} = await cli(['evidence','forget','--project','demo','--session',ref]);
      assert.equal(receipt.deleted,1);
    }
    assert.deepEqual(await history(),[]);
    stage = 'agent-grant';
    const a = await grant(cli,rootId,loaded.report);
    const b = await grant(cli,rootId,read.report);
    assert.notEqual(a.agent_id,b.agent_id);
    const first = a.frame();
    const second = b.frame();
    stage = 'agent-stream';
    // Both agents start at sequence 1. An invalid line must neither consume
    // B's sequence nor prevent processing the rest of the same stream.
    const replies = await serve(first,first,{...second,signature:first.signature},second,second);
    assert.deepEqual(replies.map(r => r.receipt?.inserted),[1,0,undefined,1,0]);
    assert.equal(replies[2].error,'agent-denied');
    const refs = new Set();
    for (const [i,reporter,kind] of [[0,a,'session-loaded'],[3,b,'tool-read']]) {
      const ref = replies[i].receipt.session_ref;
      assert.equal(replies[i+1].receipt.session_ref,ref);
      assert.notEqual(ref,sessions.get(kind).ref);
      refs.add(ref);
      const rows = await history('--session',ref);
      assert.equal(rows.length,1);
      assert.equal(rows[0].agent_id,reporter.agent_id);
      assert.equal(rows[0].kind,kind);
      assert.equal(rows[0].current,true);
    }
    assert.equal(refs.size,2);
    assert.deepEqual(await status(sessions,undefined,true),pinned);
    stage = 'agent-revoke';
    const {agent} = await cli(['agent','revoke','--project','demo','--agent',a.agent_id]);
    assert.equal(agent.revoked,true);
    const [denied,retry] = await serve(a.frame(2),second);
    assert.equal(denied.error,'agent-denied');
    assert(!denied.receipt);
    assert.equal(retry.receipt.inserted,0);
    assert.equal(retry.receipt.session_ref,replies[3].receipt.session_ref);
    const rows = await history();
    assert.equal(rows.length,2);
    assert.equal(rows.find(r => r.agent_id === a.agent_id).current,false);
    assert.equal(rows.find(r => r.agent_id === b.agent_id).current,true);
    assert.deepEqual(await status(new Set(['tool-read']),undefined,true),pinned);
    return {agents:2,invalidSignatureRejected:true,streamContinued:true,revocationIsolated:true};
  }
  async function revise() {
    const authentication = await authenticate();
    stage = 'evidence-revision';
    await writeFile(join(root,'caching.md'),'CHM_REVISED_' + randomUUID());
    await cli(['scan']);
    const next = await status(new Set());
    assert.deepEqual(await status(new Set(),undefined,true),next);
    assert.equal(next.memory_id,pinned.memory_id);
    assert.equal(next.source_id,pinned.source_id);
    assert.equal(next.version,2);
    assert.notEqual(next.binding_position,pinned.binding_position);
    const previous = await history();
    assert.equal(previous.length,2);
    assert(previous.every(row => row.version === 1 && row.current === false));
    return {sessions:sessions.size,observations:previous.length,retryDeduplicated:true,
      revisionInvalidated:true,authentication};
  }
  return {record,revise};
}

async function probe(cli, source, fixture, mode) {
  const active = mode !== 'disabled';
  const relevance = mode === 'relevant';
  const read = mode === 'read';
  return isolated('dsh-host', async ({dir,env}) => {
    const {project,root,index,topic,files} = fixture;
    const session = randomUUID();
    stage = 'source';
    if (active) await stagePlugin(env,source);
    const prompt = 'caching ' + randomUUID();
    const observed = {indexLoaded:false,topicLoaded:false,toolRead:false};
    let requests = 0;
    await modelServer((req,res,raw) => {
      assert.equal(req.method,'POST');
      assert.equal(req.url,'/chat/completions');
      const {messages,tools,model} = JSON.parse(raw);
      const contains = (m,text) => JSON.stringify(m.content).includes(text);
      assert(messages.some(m => m.role === 'user' && contains(m,prompt)));
      assert.equal(tools.some(t => t.function.name === 'memory_read'),active);
      if (++requests === 1) {
        observed.indexLoaded = messages.some(m => contains(m,index));
        observed.topicLoaded = messages.some(m => contains(m,topic));
        assert(!messages.some(m => m.role === 'tool'));
      } else {
        assert(read && requests === 2);
        const tools = messages.filter(m => m.role === 'tool' && m.tool_call_id === 'call_a');
        assert.equal(tools.length,1);
        observed.toolRead = contains(tools[0],topic);
      }
      answer(res,model,read && requests === 1);
    }, async base => {
      stage = 'host-' + mode;
      assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
      const overlay = join(dir,'probe.yml');
      const patches = [
        {id:'session-title-llm',disabled:true},
        {id:'llm-deepseek',config:{baseURL:base}},
      ];
      if (active) patches.push({insert:[{id:'memory',name:pkg,
        config:{enableEntryInjection:true,enableRelevance:relevance,enableExtraction:false}}]});
      await writeFile(overlay,JSON.stringify(patches));
      const child = {...env,DSH_TELEMETRY_DISABLED:'1',DEEPSEEK_BASE_URL:base,
        DEEPSEEK_API_KEY:'local-only-placeholder'};
      const result = await run(process.execPath,[cli,'--profile','headless','--patch',overlay,prompt],
        {env:child,cwd:project});
      assert.equal(result.code,0);
      assert.equal(result.stdout.trim(),'probe-ok');
    });
    stage = 'verification-' + mode;
    assert.equal(requests,read ? 2 : 1);
    assert.deepEqual(observed,{indexLoaded:active,topicLoaded:relevance,toolRead:read});
    for (const [name,text] of files) assert.equal(await readFile(join(root,name),'utf8'),text);
    await fixture.tracker?.record(session,observed);
    return {...observed,requests,filesUnchanged:true};
  });
}

try {
  const cli = resolve(process.argv[2]);
  const source = resolve(process.argv[3]);
  const chm = process.argv[4] && resolve(process.argv[4]);
  stage = 'version';
  const host = JSON.parse(await readFile(resolve(cli,'../../package.json'),'utf8'));
  assert.equal(host.name,'@deepseek-ai/dsh');
  assert.equal(host.version,'0.1.0-rc.8');
  const result = await isolated('dsh-project', async paths => {
    stage = 'fixture';
    const root = join(paths.project,'.dsh','memory');
    await mkdir(root,{recursive:true});
    const index = 'CHM_INDEX_' + randomUUID();
    const topic = 'CHM_TOPIC_' + randomUUID();
    const files = [['caching.md',topic],['MEMORY.md','- [Caching](caching.md) '+index]];
    for (const [name,text] of files) await writeFile(join(root,name),text,{flag:'wx'});
    const tracker = chm && await track(chm,paths,root);
    const fixture = {project:paths.project,root,index,topic,files,tracker};
    const modes = {};
    for (const mode of ['disabled','relevant','read']) modes[mode] = await probe(cli,source,fixture,mode);
    return {...modes,feedback:tracker ? await tracker.revise() : null};
  });
  console.log(JSON.stringify({harness:'dsh',version:host.version,commit,node:process.version,
    profile:'headless',...result,loadStatusVerified:chm ? true : null,passed:true}));
} catch {
  console.error(JSON.stringify({harness:'dsh',stage,passed:false}));
  process.exitCode = 1;
}
