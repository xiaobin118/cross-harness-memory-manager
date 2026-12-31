// Run against a local Claude Code binary, never a hosted model.
// With --chm, also verify a separate session with one fixed Read call.
import {randomUUID} from 'node:crypto';
import {mkdir, readFile, writeFile} from 'node:fs/promises';
import {existsSync} from 'node:fs';
import {release} from 'node:os';
import {dirname, isAbsolute, join} from 'node:path';
import {parseArgs} from 'node:util';
import {isolated, modelServer, run} from './common.mjs';
import {prepareFeedback, readId, verifiedRead} from './signed-feedback.mjs';

// A temporary home does not isolate macOS Keychain or managed instructions.
// WSL can also inherit Windows policies beyond the Linux filesystem.
export async function checkHost() {
  if (process.platform === 'darwin') throw Error('keychain');
  if (/microsoft/i.test(release())) throw Error('managed');
  const policies = process.platform === 'win32'
    ? join(process.env.ProgramFiles || 'C:\\Program Files', 'ClaudeCode')
    : '/etc/claude-code';
  if (['managed-settings.json', 'managed-settings.d', 'managed-mcp.json', 'CLAUDE.md', 'rules', 'agents']
    .some(name => existsSync(join(policies, name)))) throw Error('managed');
  if (process.platform !== 'win32') return;
  // Only test policy key presence. Never read policy values.
  await isolated('claude-policy', async ({project, env}) => {
    const powershell = join(env.SystemRoot, 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe');
    const check = String.raw`
      $ErrorActionPreference = 'Stop'
      if ((Test-Path -LiteralPath 'HKLM:\SOFTWARE\Policies\ClaudeCode') -or
          (Test-Path -LiteralPath 'HKCU:\SOFTWARE\Policies\ClaudeCode')) { exit 1 }
      exit 0`;
    const {code} = await run(powershell, ['-NoProfile', '-NonInteractive', '-Command', check],
      {cwd: project, env});
    if (code !== 0) throw Error('managed');
  });
}

function respond(res, request, readPath) {
  const message = {
    id: 'msg_local', type: 'message', role: 'assistant', model: request.model,
    content: [], stop_reason: null, stop_sequence: null,
    usage: {input_tokens: 4, output_tokens: 0},
  };
  if (!request.stream) {
    if (readPath) throw Error('stream');
    res.writeHead(200, {'content-type': 'application/json'});
    return res.end(JSON.stringify({...message, content: [{type: 'text', text: 'OK'}], stop_reason: 'end_turn'}));
  }
  res.writeHead(200, {'content-type': 'text/event-stream'});
  function send(type, payload = {}) {
    res.write('event: ' + type + '\ndata: ' + JSON.stringify({type, ...payload}) + '\n\n');
  }
  send('message_start', {message});
  const content_block = readPath ? {type:'tool_use', id:readId, name:'Read', input:{}}
    : {type:'text', text:''};
  const delta = readPath ? {type:'input_json_delta', partial_json:JSON.stringify({file_path:readPath})}
    : {type:'text_delta', text:'OK'};
  send('content_block_start', {index: 0, content_block});
  send('content_block_delta', {index: 0, delta});
  send('content_block_stop', {index: 0});
  send('message_delta', {delta: {stop_reason: readPath ? 'tool_use' : 'end_turn', stop_sequence: null}, usage: {output_tokens: 1}});
  send('message_stop');
  res.end();
}

export function checkAncestors(project) {
  // Do not import instructions from directories above the temporary project.
  for (let parent = dirname(project); ; parent = dirname(parent)) {
    for (const file of ['CLAUDE.md','CLAUDE.local.md','.claude/CLAUDE.md','.claude/rules','.git']) {
      if (existsSync(join(parent, file))) throw Error('unsafe ancestor');
    }
    if (parent === dirname(parent)) break;
  }
}

export async function claudeSession({exe, bash, project, env, mode, prompt, allowRead = false}, inspect) {
  return modelServer((req, res, body) => {
    if (req.method !== 'POST' || req.url.split('?')[0] !== '/v1/messages') {
      res.writeHead(404);
      return res.end();
    }
    const request = JSON.parse(body);
    respond(res, request, inspect(request));
  }, async base => {
    if (!/^http:\/\/127\.0\.0\.1:\d+$/.test(base)) throw Error('loopback');
    const child = {
      ...env, ANTHROPIC_BASE_URL: base, ANTHROPIC_API_KEY: 'local-only-placeholder',
      CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL: '1',
      CLAUDE_CODE_DISABLE_GIT_INSTRUCTIONS: '1',
      CLAUDE_CODE_DISABLE_BACKGROUND_TASKS: '1',
      CLAUDE_CODE_DISABLE_ARTIFACT: '1',
    };
    if (bash) child.CLAUDE_CODE_GIT_BASH_PATH = bash;
    if (mode !== 'default') child.CLAUDE_CODE_DISABLE_AUTO_MEMORY = mode === 'enabled' ? '0' : '1';
    // The offline Linux acceptance guest can be CPU-emulated.
    const options = {cwd: project, env: child, timeout: process.platform === 'linux' ? 180000 : 60000};
    const info = await run(exe, ['--version'], options);
    const version = info.stdout.match(/^\d+\.\d+\.\d+/)?.[0];
    if (info.code !== 0 || !version) throw Error('version');
    const args = [
      '-p', prompt, '--model', 'claude-sonnet-4-6', '--no-session-persistence', '--output-format', 'json',
      '--setting-sources', 'user', '--strict-mcp-config', '--mcp-config', '{"mcpServers":{}}',
      '--disable-slash-commands', '--permission-mode', 'dontAsk',
      ...(allowRead ? ['--tools','Read','--allowedTools','Read'] : ['--tools','']),
    ];
    const result = await run(exe, args, options);
    if (result.code !== 0) throw Error('session');
    const turn = JSON.parse(result.stdout);
    if (!turn.session_id || turn.is_error || turn.result !== 'OK') throw Error('turn');
    return {version, id:turn.session_id};
  });
}

async function probe(exe, bash, mode, withIndex = true, chm) {
  return isolated('claude', async ({dir, project, env}) => {
    checkAncestors(project);
    const memory = join(dir, 'memory');
    await mkdir(memory);
    const index = 'CHM_INDEX_' + randomUUID();
    const topic = 'CHM_TOPIC_' + randomUUID();
    const prompt = 'Reply OK. Local check ' + randomUUID();
    const files = [
      ['shared.md', '# Project note\n' + topic + '\n'],
    ];
    if (withIndex) files.push(['MEMORY.md', '- [Project note](shared.md) ' + index + '\n']);
    for (const [name, text] of files) await writeFile(join(memory, name), text, {flag: 'wx'});
    const readPath = join(memory, 'shared.md');
    const submit = chm && await prepareFeedback(chm, {dir, project, env}, memory, 'claude');
    const settings = {autoMemoryDirectory: memory, disableAllHooks: true, enabledPlugins: {}};
    if (mode !== 'default') settings.autoMemoryEnabled = mode === 'enabled';
    await writeFile(join(env.CLAUDE_CONFIG_DIR, 'settings.json'), JSON.stringify(settings));
    const matches = [];
    const session = await claudeSession({
      exe, bash, project, env, mode, prompt, allowRead:Boolean(submit),
    }, request => {
      if (JSON.stringify(request.messages ?? []).includes(prompt)) {
        if (submit && matches.length === 1) {
          matches.push({tool_read:verifiedRead(request.messages, readPath, files[0][1])});
          return;
        }
        const context = JSON.stringify([request.system, request.messages]);
        matches.push({index_loaded: context.includes(index), topic_loaded: context.includes(topic)});
        if (submit && matches.length === 1) return readPath;
      }
    });
    if (matches.length !== (submit ? 2 : 1)) throw Error('session');
    let files_unchanged = withIndex === existsSync(join(memory, 'MEMORY.md'));
    for (const [name, text] of files) {
      if ((await readFile(join(memory, name), 'utf8')) !== text) files_unchanged = false;
    }
    const evidence = {...matches[0], ...matches[1], files_unchanged};
    if (submit) evidence.feedback = await submit(evidence);
    return {...session, evidence};
  });
}

if (import.meta.main) try {
  const {positionals, values:{chm}} = parseArgs({options:{chm:{type:'string'}}, allowPositionals:true});
  const [exe, bash] = positionals;
  if (positionals.length > 2 || !exe || !isAbsolute(exe) || (bash && !isAbsolute(bash)) || chm === '') throw Error('usage');
  await checkHost();
  const modes = {
    disabled: await probe(exe, bash, 'disabled'),
    topic_only: await probe(exe, bash, 'default', false),
    default: await probe(exe, bash, 'default'),
    enabled: await probe(exe, bash, 'enabled'),
  };
  if (chm) modes.read = await probe(exe, bash, 'enabled', true, chm);
  const sessions = Object.values(modes);
  const version = modes.default.version;
  const distinct_sessions = new Set(sessions.map(s => s.id)).size === sessions.length;
  const passed = distinct_sessions && sessions.every(s =>
    s.version === version && s.evidence.files_unchanged && !s.evidence.topic_loaded)
    && !modes.disabled.evidence.index_loaded && !modes.topic_only.evidence.index_loaded
    && modes.default.evidence.index_loaded && modes.enabled.evidence.index_loaded;
  const results = Object.fromEntries(Object.entries(modes).map(([key, value]) => [key, value.evidence]));
  console.log(JSON.stringify({harness: 'claude', version, distinct_sessions, ...results, passed}));
  if (!passed) process.exitCode = 1;
} catch (error) {
  const safe = ['usage','unsafe ancestor','version','session','turn','loopback','managed','keychain',
    'probe timeout','probe output limit','probe request failed'];
  const stage = safe.includes(error.message) ? error.message : 'probe';
  console.log(JSON.stringify({harness: 'claude', passed: false, stage}));
  process.exitCode = 1;
}
