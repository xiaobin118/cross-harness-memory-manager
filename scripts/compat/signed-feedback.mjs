// Opt-in checks for synthetic Claude and Codex sessions only.
import assert from 'node:assert/strict';
import {createHash, generateKeyPairSync, randomBytes, randomUUID, sign} from 'node:crypto';
import {join, resolve} from 'node:path';
import {run} from './common.mjs';

export const readId = 'toolu_chm_read';

// Claude Code 2.1.220 returns numbered lines. Require the complete fixture in
// the next user tool result, never a marker echoed in the assistant request.
export function verifiedRead(messages, path, text) {
  const [assistant, user] = messages.slice(-2);
  if (assistant?.role !== 'assistant' || user?.role !== 'user') return false;
  if (!Array.isArray(assistant.content) || !Array.isArray(user.content)) return false;
  const calls = assistant.content.filter(block => block.type === 'tool_use');
  const results = user.content.filter(block => block.type === 'tool_result');
  const [call] = calls, [result] = results;
  return calls.length === 1 && call.id === readId && call.name === 'Read'
    && call.input?.file_path === path && results.length === 1
    && result.tool_use_id === readId && !result.is_error
    && result.content === text.split('\n').map((line, i) => (i + 1) + '\t' + line).join('\n');
}

// Take a snapshot before the host runs. Only the probe has the signing key
// and a separate random vault key. No system credential store is needed.
export async function prepareFeedback(chm, {dir, env, project}, root, harness) {
  const claude = harness === 'claude';
  assert(claude || harness === 'codex');
  const state = join(dir, 'state');
  const key = randomBytes(32);
  async function cli(args, input = '') {
    const child = await run(resolve(chm), ['--state-dir', state, '--json', 'memory',
      ...args, '--project', 'probe'], {env, cwd: project, input});
    assert.equal(child.code, 0);
    const result = JSON.parse(child.stdout);
    assert.equal(result.schema_version, 1);
    return result;
  }
  const {root: {id}} = await cli(['root','add','--harness',harness,'--path',root]);
  // Match the source-v1 identity in src/model.rs, independent of row order.
  const file = claude ? 'shared.md' : 'memory_summary.md';
  const source = createHash('sha256').update(JSON.stringify(['source-v1', id, file])).digest('hex');
  async function status() {
    const {items} = await cli(['load-status','--authenticated-only']);
    assert.equal(items.length, claude ? 1 : 2);
    assert(items.every(item => item.harness === harness && item.accepts_evidence === claude
      && item.session_loaded === 'unknown' && item.file_published === 'unknown'));
    if (!claude) assert(items.every(item => item.tool_read === 'unknown'
      && item.authenticated_sessions === 0 && item.recorded_sessions === 0));
    const target = items.find(item => item.source_id === source);
    assert(target);
    return target;
  }
  async function snapshot() {
    const {gaps} = await cli(['scan','--key-stdin'], key);
    assert.deepEqual(gaps, []);
    const item = await status();
    assert.equal(item.version, 1);
    assert.equal(item.authenticated_sessions, 0);
    assert.equal(item.tool_read, 'unknown');
    return item;
  }
  const before = await snapshot();
  const {publicKey, privateKey} = generateKeyPairSync('ed25519');
  const hex = Buffer.from(publicKey.export({format:'jwk'}).x, 'base64url').toString('hex');
  const {agent: {agent_id}} = await cli(['agent','grant','--root',id,'--public-key',hex]);

  return async observed => {
    assert(observed.files_unchanged);
    if (claude) {
      assert(observed.index_loaded && !observed.topic_loaded && observed.tool_read);
    } else {
      // Only the summary file itself was observed. Its signed submission is
      // a negative control for policy enforcement. Never target the handbook.
      assert(observed.summary_loaded && observed.summary_in_developer && !observed.handbook_loaded);
      const {items} = await cli(['diagnose']);
      assert.equal(items.length, 2);
      assert(items.every(item => item.reasons.includes('restricted')));
    }
    assert.deepEqual(await snapshot(), before);
    const {memory_id, source_id, version, binding_position} = before;
    const kind = claude ? 'tool-read' : 'session-loaded';
    const report = {schema_version:1, producer:'external', session_id:randomUUID(),
      observations:[{memory_id, source_id, version, binding_position, kind}]};
    const payload = JSON.stringify({schema_version:1, project:'probe', agent_id, sequence:1, report});
    const signature = sign(null, Buffer.from('chm-evidence-v1\n' + payload), privateKey).toString('hex');
    const send = () => cli(['evidence','serve'], JSON.stringify({payload,signature}) + '\n');
    const reply = await send();
    if (claude) {
      assert.equal(reply.receipt.inserted, 1);
      const {receipt} = await send();
      assert.equal(receipt.inserted, 0);
      assert.equal(receipt.session_ref, reply.receipt.session_ref);
    } else {
      assert.equal(reply.error, 'invalid-input');
      assert(!reply.receipt);
    }
    const {items: agents} = await cli(['agent','list']);
    assert.equal(agents.length, 1);
    assert.equal(agents[0].agent_id, agent_id);
    const {last_seq} = agents[0];
    assert.equal(last_seq, claude ? 1 : 0);
    const {items: rows} = await cli(['evidence','list']);
    const after = await status();
    assert.equal(rows.length, last_seq);
    assert.equal(after.authenticated_sessions, last_seq);
    assert.equal(after.recorded_sessions, last_seq);
    if (claude) {
      assert.equal(after.tool_read, 'reported');
      assert.equal(rows[0].agent_id, agent_id);
      assert.equal(rows[0].kind, kind);
      assert.equal(rows[0].source_id, source);
      assert.equal(rows[0].session_ref, reply.receipt.session_ref);
      assert.equal(rows[0].current, true);
    }
    return {last_seq, authenticated_sessions:after.authenticated_sessions,
      session_loaded:after.session_loaded, tool_read:after.tool_read,
      ...(claude ? {retry_deduplicated:true} : {restricted_summary_rejected:true})};
  };
}
