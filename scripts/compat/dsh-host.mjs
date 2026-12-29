// node scripts/compat/dsh-host.mjs <dsh/lib/bin.js> <plugin checkout> [chm]
import assert from 'node:assert/strict';
import {createHash, randomUUID} from 'node:crypto';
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

async function checkStatus(chm, {dir,env,project}, root, observed) {
  stage = 'load-status';
  const state = join(dir,'state');
  async function cli(args, input = '') {
    const result = await run(chm,['--state-dir',state,'--json','memory',...args],{env,cwd:project,input});
    assert.equal(result.code,0);
    return JSON.parse(result.stdout);
  }
  await cli(['root','add','--harness','dsh','--project','demo','--path',root]);
  await cli(['scan']);
  const args = ['load-status','--project','demo'];
  const {items} = await cli(args);
  assert.equal(items.length,1);
  const {memory_id,source_id,version,binding_position,session_loaded,tool_read} = items[0];
  assert.equal(session_loaded,'unknown');
  assert.equal(tool_read,'unknown');
  const observations = [];
  if (observed.topicLoaded) observations.push({memory_id,source_id,version,binding_position,kind:'session-loaded'});
  if (observed.toolRead) observations.push({memory_id,source_id,version,binding_position,kind:'tool-read'});
  if (!observations.length) return;
  const result = await cli([...args,'--evidence-stdin'],JSON.stringify({schema_version:1,observations}));
  assert.equal(result.items.length,1);
  assert.equal(result.items[0].session_loaded,observed.topicLoaded ? 'reported' : 'unknown');
  assert.equal(result.items[0].tool_read,observed.toolRead ? 'reported' : 'unknown');
}

async function probe(cli, source, chm, mode) {
  const active = mode !== 'disabled';
  const relevance = mode === 'relevant';
  const read = mode === 'read';
  return isolated('dsh-host', async paths => {
    const {dir,project,env} = paths;
    stage = 'source';
    if (active) await stagePlugin(env,source);
    const root = join(project,'.dsh','memory');
    await mkdir(root,{recursive:true});
    const prompt = 'caching ' + randomUUID();
    const index = 'CHM_INDEX_' + randomUUID();
    const topic = 'CHM_TOPIC_' + randomUUID();
    const files = [['caching.md',topic],['MEMORY.md','- [Caching](caching.md) '+index]];
    for (const [name,text] of files) await writeFile(join(root,name),text);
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
        observed.toolRead = messages.some(m => m.role === 'tool' &&
          m.tool_call_id === 'call_a' && contains(m,topic));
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
    if (chm) await checkStatus(chm,paths,root,observed);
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
  const result = {};
  for (const mode of ['disabled','relevant','read']) result[mode] = await probe(cli,source,chm,mode);
  console.log(JSON.stringify({harness:'dsh',version:host.version,commit,node:process.version,
    profile:'headless',...result,loadStatusVerified:chm ? true : null,passed:true}));
} catch {
  console.error(JSON.stringify({harness:'dsh',stage,passed:false}));
  process.exitCode = 1;
}
