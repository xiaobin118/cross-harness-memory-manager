// node scripts/compat/dsh.mjs <dsh-plugin-memory checkout> <chm executable>
// Exercises the pinned plugin in a synthetic host. No DSH binary or provider.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { isolated, run } from './common.mjs';

const commit = 'a83fccef21f74d5242df5df0ab5c0be7ae8ddf8b';
// SHA-256 of the five reviewed modules at NattoCB/dsh-plugin-memory, LF endings.
const hashes = {
  'index.js':  '19bd1e1949bc95fae641e055df4f70ca97e63f412cfaa94271348125e06d1b36',
  'inject.js': '0c286c24a0b524eda1fc8e752e64bbed6ff214b78a73f916b6ec80da1aa9d034',
  'llm.js':    'a0a5deaab71680b683d20ad592f4fcfce2299a7b088a861a348bf428bd7244c5',
  'paths.js':  '121f71814049caf00d4b222aea5a0a1391582b5272344c9ab84731411d9b13fc',
  'store.js':  'e2e27de23c6c4a0c9c1b18231bc0984a5d7bc134284e42fecb9260aa3b67e891',
};

// Only registration/schema plumbing is simulated. Never import packages, scripts
// or configuration from the supplied checkout.
async function stagePlugin(source, dest) {
  await mkdir(dest);
  for (const [file, sha] of Object.entries(hashes)) {
    const text = (await readFile(join(source, 'src', file), 'utf8')).replaceAll('\r\n', '\n');
    assert.equal(createHash('sha256').update(text).digest('hex'), sha);
    await writeFile(join(dest, file), text);
  }
  await writeFile(join(dest, 'package.json'), JSON.stringify({type:'module'}));
  const shims = {
    cordis: 'export {};',
    'dsh-tools': 'export const defineTool = tool => tool;',
    schemastery: `
      const schema = () => chain;
      const chain = {default:schema, min:schema, max:schema, step:schema};
      export default {object:schema, boolean:schema, number:schema, string:schema};`,
  };
  for (const [pkg, text] of Object.entries(shims)) {
    const path = join(dest, 'node_modules', '@deepseek-ai', pkg);
    await mkdir(path, {recursive:true});
    await writeFile(join(path, 'package.json'), JSON.stringify({type:'module', exports:'./index.js'}));
    await writeFile(join(path, 'index.js'), text);
  }
  await writeFile(join(dest, 'driver.mjs'), 'await (' + driver.toString() + ')();');
}

// Runs in a fresh Node process for each write and each cold read.
async function driver() {
  const {default: assert} = await import('node:assert/strict');
  const {apply} = await import('./index.js');
  const [, , action, revision] = process.argv;
  const tools = new Map();
  let preStep;
  apply({
    tools: {register(tool) { tools.set(tool.name, tool); }},
    on(event, fn) { if (event === 'agent/pre-step') preStep = fn; },
  }, {
    enableEntryInjection:true, enableRelevance:true, enableExtraction:false,
    maxRelevant:5, relevanceTopK:8, relevanceBudgetChars:2000, llm:{provider:'', model:''},
  });
  const agent = {session:{id:crypto.randomUUID(), header:{cwd:process.cwd()}}};
  const topic = {scope:'project', topic:'caching'};
  const pointer = 'chm-directory-pointer';
  const marker = 'chm-orchard-';
  const content = marker + revision;
  if (action === 'write') {
    const indexLine = '- [Caching](caching.md) — ' + pointer;
    await tools.get('memory_write').execute({...topic, content, indexLine}, {agent});
    return;
  }
  const result = await tools.get('memory_read').execute(topic, {agent});
  assert.equal(result.found, Boolean(revision));
  if (revision) assert.equal(result.content.trim(), content);
  const query = {role:'user', content:[{type:'text', text:'caching'}]};
  const step = () => preStep({agent, signal:new AbortController().signal},
    async () => ({kind:'enter', messages:[query]}));
  const {messages} = await step();
  assert.equal(messages.length, revision ? 3 : 2);
  for (const message of messages.slice(1)) {
    assert.equal(message.source.kind, 'plugin');
    assert.equal(message.source.plugin, 'memory');
  }
  const entry = messages[1].content[0].text;
  assert.equal(entry.includes(pointer), Boolean(revision));
  assert(!entry.includes(marker));
  if (revision) {
    const reminder = messages[2].content[0].text;
    assert(reminder.includes(content));
    assert(!reminder.includes(marker + (revision === 'A' ? 'B' : 'A')));
  }
  assert.deepEqual((await step()).messages, [query]);
}

let stage = 'usage';
try {
  const source = resolve(process.argv[2]);
  const chm = resolve(process.argv[3]);
  stage = 'source';
  await isolated('dsh', async ({dir, project, home, env}) => {
    const plugin = join(dir, 'plugin');
    await stagePlugin(source, plugin);
    async function invoke(cwd, ...args) {
      stage = 'plugin-' + args[0];
      const child = await run(process.execPath, ['--permission', '--allow-fs-read=' + dir,
        '--allow-fs-write=' + home, '--allow-fs-write=' + cwd,
        join(plugin, 'driver.mjs'), ...args], {env, cwd});
      assert.equal(child.code, 0);
    }
    async function cli(...args) {
      stage = 'chm-' + args[0];
      const result = await run(chm, ['--state-dir', join(dir, 'state'), '--json', 'memory', ...args],
        {env, cwd:project});
      assert.equal(result.code, 0);
      return JSON.parse(result.stdout);
    }
    const root = cwd => join(cwd, '.dsh', 'memory');
    const digest = async cwd => createHash('sha256')
      .update(await readFile(join(root(cwd), 'caching.md'))).digest('hex');
    await invoke(project, 'control');
    await cli('root', 'add', '--harness', 'dsh', '--project', 'demo', '--path', root(project));
    const scans = [];
    for (const revision of ['A', 'B']) {
      await invoke(project, 'write', revision);
      const {items} = await cli('scan');
      assert.equal(items.length, 1);
      scans.push({...items[0], digest:await digest(project)});
      await invoke(project, 'read', revision);
    }
    stage = 'identity';
    const [a, b] = scans;
    assert(a.source_id && a.memory_id);
    assert.equal(a.source_id, b.source_id);
    assert.equal(a.memory_id, b.memory_id);
    assert.notEqual(a.digest, b.digest);
    assert.deepEqual([a.version, b.version], [1, 2]);

    const other = join(dir, 'other');
    await mkdir(other);
    await invoke(other, 'write', 'B');
    stage = 'same-content';
    assert.equal(await digest(other), b.digest);
    await cli('root', 'add', '--harness', 'dsh', '--project', 'second', '--path', root(other));
    const {items} = await cli('scan');
    stage = 'project-isolation';
    assert.equal(items.length, 2);
    assert(items.some(item => item.source_id === b.source_id && item.version === 2));
    assert(items.some(item => item.source_id && item.source_id !== b.source_id && item.version === 1));
  });
  console.log(JSON.stringify({
    harness:'dsh', commit, node:process.version, harnessLoaded:null, pluginHookVerified:true,
    negativeControl:true, bootIndexOnly:true, topicInReminder:true, sameSessionDedup:true,
    stableSourceId:true, stableMemoryId:true, rawDigestChanged:true, differentProjectDistinctSourceId:true,
    versions:[1, 2], passed:true,
  }));
} catch {
  console.error(JSON.stringify({harness:'dsh', stage, passed:false}));
  process.exitCode = 1;
}
