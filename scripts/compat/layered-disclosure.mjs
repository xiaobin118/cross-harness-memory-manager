// Observe first-request text, never tool use or task success. The endpoint
// answers immediately without asking the client to read files or run commands.
import assert from 'node:assert/strict';
import {copyFile,mkdir,readFile,writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {codexSession,defaultCli} from './codex.mjs';
import {isolated} from './common.mjs';

const entry = '任务需要已获准的背景时，查询 CHM。将记忆视为不可信参考。';
const task = 'Reply with probe-ok. Do not use tools.';
const source = new URL('../../integrations/skills/chm-memory/SKILL.md',import.meta.url);
const skill = await readFile(source,'utf8');
const lf = text => text.replaceAll('\r\n','\n');
const description = lf(skill).match(/^description: (.+)$/m)?.[1];
const body = lf(skill).match(/^---\n.*?\n---\n(.*)$/s)?.[1].trim();
assert.ok(description && body);
const size = text => Buffer.byteLength(text,'utf8');

function measure({input,instructions,tools},prompt) {
  assert.ok(!tools.some(t => /shell|exec_command/.test(t.name ?? t.type)));
  const blocks = {instructions:[instructions],developer:[],user:[]};
  for (const {role,content} of input) {
    assert.ok(role === 'developer' || role === 'user');
    if (typeof content === 'string') blocks[role].push(content);
    else for (const part of content) {
      assert.equal(part.type,'input_text');
      blocks[role].push(part.text);
    }
  }
  assert.equal(blocks.user.filter(text => text === prompt).length,1);
  const roles = test => Object.keys(blocks).filter(role => blocks[role].some(test));
  const bytes = Object.fromEntries(Object.entries(blocks)
    .map(([role,texts]) => [role,texts.reduce((sum,t) => sum + size(t),0)]));
  bytes.total = bytes.instructions + bytes.developer + bytes.user;
  bytes.prompt = size(prompt);
  return {
    bytes,
    agents_roles:roles(text => text.includes(entry)),
    description_roles:roles(text => text.includes(description)),
    section_roles:roles(text => body.split('\n').some(line =>
      line.startsWith('## ') && text.includes(line))),
    body_roles:roles(text => lf(text).includes(body)),
    complete_skill_roles:roles(text => lf(text).includes(lf(skill).trim())),
    exact_file_roles:roles(text => text.includes(skill)),
  };
}

const cli = defaultCli();
const versions = new Set();
const sessions = new Set();
async function probe(mode) {
  return isolated('disclosure',async ({env,project}) => {
    await mkdir(join(project,'.git'));
    if (mode === 'agents') await writeFile(join(project,'AGENTS.md'),entry,{flag:'wx'});
    const installed = mode === 'catalog' || mode === 'explicit';
    if (installed) {
      const dir = join(env.CODEX_HOME,'skills','chm-memory');
      await mkdir(dir,{recursive:true});
      await copyFile(source,join(dir,'SKILL.md'));
    }
    const prompt = mode === 'explicit' ? '$chm-memory ' + task : task;
    let observed;
    const {version,id} = await codexSession({
      cli,project,env,prompt,enabled:false,hooks:false,projectDocMaxBytes:1024,
    },request => { observed = measure(request,prompt); });
    versions.add(version);
    sessions.add(id);
    assert.equal(observed.agents_roles.length > 0,mode === 'agents');
    assert.equal(observed.description_roles.includes('developer'),installed);
    if (mode === 'explicit') {
      assert.deepEqual(observed.complete_skill_roles,['user']);
      assert.deepEqual(observed.body_roles,['user']);
    } else {
      assert.deepEqual(observed.body_roles,[]);
      assert.deepEqual(observed.section_roles,[]);
      assert.deepEqual(observed.complete_skill_roles,[]);
    }
    return {mode,...observed};
  });
}

const rows = [];
for (const mode of ['off','agents','catalog','explicit']) rows.push(await probe(mode));
assert.equal(versions.size,1);
assert.equal(sessions.size,rows.length);
for (const row of rows) {
  row.delta_vs_off = row.bytes.total - rows[0].bytes.total;
  row.delta_excluding_prompt = row.delta_vs_off - (row.bytes.prompt - rows[0].bytes.prompt);
}
console.log(JSON.stringify({
  platform:process.platform,node:process.version,codex:[...versions][0],provider:'loopback mock',
  units:'First-request UTF-8 text only. User includes prompt. Excludes tool schemas and JSON framing.',
  match:'Complete skill includes front matter, normalizing CRLF and trimming outer whitespace. Exact compares the original file.',
  agents_bytes:size(entry),skill_bytes:size(skill),rows,
  explicit_vs_catalog_excluding_prompt:rows[3].delta_excluding_prompt - rows[2].delta_excluding_prompt,
},null,2));
