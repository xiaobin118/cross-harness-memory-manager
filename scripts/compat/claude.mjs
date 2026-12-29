// Run against a local Claude Code binary, never a hosted model.
// Only marker presence in the first matching Messages request is reported.
import {randomUUID} from 'node:crypto';
import {mkdir, readFile, writeFile} from 'node:fs/promises';
import {existsSync} from 'node:fs';
import {release} from 'node:os';
import {dirname, isAbsolute, join} from 'node:path';
import {isolated, modelServer, run} from './common.mjs';

const [exe, bash] = process.argv.slice(2);

// A temporary home does not isolate macOS Keychain or managed instructions.
// WSL can also inherit Windows policies beyond the Linux filesystem.
async function checkHost() {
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

function respond(res, request) {
  const message = {
    id: 'msg_local', type: 'message', role: 'assistant', model: request.model,
    content: [], stop_reason: null, stop_sequence: null,
    usage: {input_tokens: 4, output_tokens: 0},
  };
  if (!request.stream) {
    res.writeHead(200, {'content-type': 'application/json'});
    return res.end(JSON.stringify({...message, content: [{type: 'text', text: 'OK'}], stop_reason: 'end_turn'}));
  }
  res.writeHead(200, {'content-type': 'text/event-stream'});
  function send(type, payload = {}) {
    res.write('event: ' + type + '\ndata: ' + JSON.stringify({type, ...payload}) + '\n\n');
  }
  send('message_start', {message});
  send('content_block_start', {index: 0, content_block: {type: 'text', text: ''}});
  send('content_block_delta', {index: 0, delta: {type: 'text_delta', text: 'OK'}});
  send('content_block_stop', {index: 0});
  send('message_delta', {delta: {stop_reason: 'end_turn', stop_sequence: null}, usage: {output_tokens: 1}});
  send('message_stop');
  res.end();
}

async function probe(mode, withIndex = true) {
  return isolated('claude', async ({dir, project, env}) => {
    // Do not import instructions from directories above the temporary project.
    for (let parent = dirname(project); ; parent = dirname(parent)) {
      for (const file of ['CLAUDE.md','CLAUDE.local.md','.claude/CLAUDE.md','.claude/rules','.git']) {
        if (existsSync(join(parent, file))) throw Error('unsafe ancestor');
      }
      if (parent === dirname(parent)) break;
    }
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
    const settings = {autoMemoryDirectory: memory, disableAllHooks: true, enabledPlugins: {}};
    if (mode !== 'default') settings.autoMemoryEnabled = mode === 'enabled';
    await writeFile(join(env.CLAUDE_CONFIG_DIR, 'settings.json'), JSON.stringify(settings));
    const matches = [];
    return modelServer((req, res, body) => {
      if (req.method !== 'POST' || req.url.split('?')[0] !== '/v1/messages') {
        res.writeHead(404);
        return res.end();
      }
      const request = JSON.parse(body);
      if (JSON.stringify(request.messages ?? []).includes(prompt)) {
        const context = JSON.stringify([request.system, request.messages]);
        matches.push({index_loaded: context.includes(index), topic_loaded: context.includes(topic)});
      }
      respond(res, request);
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
      const options = {cwd: project, env: child};
      const info = await run(exe, ['--version'], options);
      const version = info.stdout.match(/^\d+\.\d+\.\d+/)?.[0];
      if (info.code !== 0 || !version) throw Error('version');
      const args = [
        '-p', prompt, '--model', 'claude-sonnet-4-6', '--no-session-persistence', '--output-format', 'json',
        '--setting-sources', 'user', '--strict-mcp-config', '--mcp-config', '{"mcpServers":{}}',
        '--disable-slash-commands', '--tools', '', '--permission-mode', 'dontAsk',
      ];
      const result = await run(exe, args, options);
      if (result.code !== 0 || matches.length !== 1) throw Error('session');
      const turn = JSON.parse(result.stdout);
      if (!turn.session_id || turn.is_error || turn.result !== 'OK') throw Error('turn');
      let files_unchanged = withIndex === existsSync(join(memory, 'MEMORY.md'));
      for (const [name, text] of files) {
        if ((await readFile(join(memory, name), 'utf8')) !== text) files_unchanged = false;
      }
      return {version, id: turn.session_id, evidence: {...matches[0], files_unchanged}};
    });
  });
}

try {
  if (!exe || !isAbsolute(exe) || (bash && !isAbsolute(bash))) throw Error('usage');
  await checkHost();
  const modes = {
    disabled: await probe('disabled'),
    topic_only: await probe('default', false),
    default: await probe('default'),
    enabled: await probe('enabled'),
  };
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
  const safe = ['usage','unsafe ancestor','version','session','turn','loopback','managed','keychain'];
  const stage = safe.includes(error.message) ? error.message : 'probe';
  console.log(JSON.stringify({harness: 'claude', passed: false, stage}));
  process.exitCode = 1;
}
