import assert from 'node:assert/strict';
// Run only from the isolated shared-recall lab. Each host gets an empty
// home and a fresh process. Only the synthetic project and STATE are shared.
import {existsSync} from 'node:fs';
import {lstat, readdir, writeFile} from 'node:fs/promises';
import {delimiter, isAbsolute, join} from 'node:path';
import {hookConfig} from '../../integrations/recall-clients/configure.mjs';
import {checkHost, checkAncestors, claudeSession} from './claude.mjs';
import {codexSession, defaultCli} from './codex.mjs';
import {isolated} from './common.mjs';

function claudeCli() {
  if (process.platform !== 'win32') return {exe:'claude'};
  const dirs = process.env.PATH.split(delimiter).filter(isAbsolute);
  const exe = dirs.map(dir => join(dir,'node_modules/@anthropic-ai/claude-code/bin/claude.exe'))
    .find(existsSync);
  // Exclude the Windows system32 WSL launcher.
  const git = dirs.find(dir => existsSync(join(dir,'git.exe'))
    && existsSync(join(dir,'../bin/bash.exe')));
  if (!git || !exe) throw Error('Claude Code or Git Bash missing');
  return {exe, bash:join(git,'../bin/bash.exe')};
}

async function checkProject(cwd) {
  checkAncestors(cwd);
  const system = process.platform === 'win32'
    ? join(process.env.ProgramData || 'C:\\ProgramData','OpenAI','Codex')
    : '/etc/codex';
  // The one-shot Codex trust flag is only safe with no other hook sources.
  const git = join(cwd,'.git');
  if (existsSync(system) || !(await lstat(git)).isDirectory() || (await readdir(git)).length
      || ['.codex','.claude','.agents','CLAUDE.md','CLAUDE.local.md','AGENTS.md']
        .some(file => existsSync(join(cwd,file)))) throw Error('unsafe probe project');
}

function textBlocks(messages,role) {
  return messages.filter(m => m.role === role).flatMap(m =>
    typeof m.content === 'string' ? [m.content] : m.content.map(c => c.text).filter(Boolean));
}

// Parse a complete record from the actual request. Prompt, index, summary,
// a matching body in an unrelated field or a partial ID cannot satisfy this.
export function observedItem(host, messages, query, expected, single = false) {
  if (!textBlocks(messages,'user').includes(query)) throw Error('task absent');
  const claude = host === 'claude';
  const marker = claude ? 'UserPromptSubmit hook additional context: CHM recall.' : 'CHM recall.';
  const blocks = textBlocks(messages,claude ? 'user' : 'developer').filter(t => t.includes(marker));
  if (blocks.length !== 1) return null;
  const line = blocks[0].split('\n').find(s => s.startsWith('{"items":'));
  if (!line) return null;
  const {items} = JSON.parse(line);
  if (single && items.length !== 1) return null;
  const matches = items.filter(i => i.memory_id === expected.memory_id);
  const [item] = matches;
  if (matches.length !== 1 || item.version !== expected.version || item.body !== expected.body
      || !item.source_id || (expected.source_id && item.source_id !== expected.source_id)
      || (expected.scope && item.scope !== expected.scope)
      || (expected.harness && item.harness !== expected.harness)) return null;
  if (expected.hint !== undefined) assert.deepEqual(item,expected);
  return item;
}

const sessions = new Set();

async function probe(host,{chm,state,cwd,query,expected,mode = 'recall',activity = false, forbidden}) {
  return isolated('recall-'+host, async ({env}) => {
    await checkProject(cwd);
    if (mode === 'unavailable') chm = join(env.HOME,'absent-chm');
    const config = mode === 'disabled' ? {} : hookConfig(host,chm,state,...(expected.hint ? ['--profile'] : []),...(activity ? ['--activity'] : []));
    const options = {env,project:cwd,prompt:query};
    const requests = [];
    let session;
    if (host === 'claude') {
      const settings = {...config,enabledPlugins:{},autoMemoryEnabled:false};
      await writeFile(join(env.CLAUDE_CONFIG_DIR,'settings.json'),JSON.stringify(settings),{flag:'wx'});
      session = await claudeSession({...options,...claudeCli(),mode:'disabled'}, ({messages}) => {
        if (textBlocks(messages,'user').includes(query)) requests.push(messages);
      });
    } else {
      if (config.hooks) {
        await writeFile(join(env.CODEX_HOME,'hooks.json'),JSON.stringify(config),{flag:'wx'});
      }
      session = await codexSession({
        ...options,cli:defaultCli(),enabled:false,hooks:true,
        args:config.hooks ? ['--dangerously-bypass-hook-trust'] : [],
      }, ({input}) => { requests.push(input); });
    }
    if (sessions.has(session.id) || requests.length !== 1) throw Error(host+' session');
    sessions.add(session.id);
    if (forbidden) assert.ok(!JSON.stringify(requests[0]).includes(forbidden));
    const item = observedItem(host,requests[0],query,expected,activity);
    if (mode !== 'recall') {
      const context = JSON.stringify(requests[0]);
      if (item || context.includes(expected.memory_id) || context.includes('CHM recall.')
          || context.includes((expected.hint ?? expected.body).trim())) {
        throw Error(host+' unexpected recall');
      }
      return {version:session.version, mode, session_loaded:'unknown', first_request_verified:true};
    }
    if (!item) throw Error(host+' recall absent');
    return {
      version:session.version, mode:'automatic', session_loaded:true, ...(expected.hint ? {hint_verified:true} : {body_verified:true}),
      first_request_verified:true,
      memory_id:item.memory_id, memory_version:item.version, source_id:item.source_id,
      harness:item.harness, scope:item.scope,
    };
  });
}

export async function probeClients(options) {
  const {cwd,query,expected,mode = 'recall'} = options;
  if (!['recall','disabled','unavailable'].includes(mode)
      || !isAbsolute(cwd) || !query.trim() || !(expected.hint ?? expected.body)?.trim()
      || !expected.memory_id || query.includes((expected.hint ?? expected.body).trim())
      || query.includes(expected.memory_id)) throw Error('bad probe input');
  await checkHost();
  return {claude:await probe('claude',options), codex:await probe('codex',options)};
}

// Inspect only a synthetic project under an isolated Codex home.
export async function inspectCodexHints({chm,state,project,prompt,enabled,expected,mode='--layered-codex'}) {
  return isolated('layered-codex', async ({env}) => {
    await checkProject(project);
    if (enabled) {
      const config = hookConfig('codex',chm,state,mode);
      await writeFile(join(env.CODEX_HOME,'hooks.json'), JSON.stringify(config), {flag:'wx'});
    }
    const requests = [];
    const session = await codexSession({
      cli:defaultCli(), project, env, prompt, hooks:true, enabled:false,
      args:enabled ? ['--dangerously-bypass-hook-trust'] : [],
    }, request => requests.push(request));
    assert.equal(requests.length,1);
    const {input} = requests[0];
    const texts = role => input.filter(m => m.role === role)
      .flatMap(m => typeof m.content === 'string' ? [m.content] : m.content.map(c => c.text ?? ''));
    assert.ok(texts('user').includes(prompt));
    const context = JSON.stringify(requests[0]);
    const blocks = texts('developer').filter(t => t.includes('CHM recall.'));

    assert.equal(blocks.length, Number(expected.length > 0));
    const items = blocks.length ? JSON.parse(blocks[0].split('\n')
      .find(line => line.startsWith('{"items":'))).items : [];
    return {version:session.version,items,context};
  });
}
