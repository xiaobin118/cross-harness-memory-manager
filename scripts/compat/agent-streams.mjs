// node scripts/compat/agent-streams.mjs <chm executable>
// Two independent writers share one temporary CHM DB and one synthetic topic.
// Only counters leave the temporary environment.
import assert from 'node:assert/strict';
import {generateKeyPairSync, randomUUID, sign} from 'node:crypto';
import {mkdir, writeFile} from 'node:fs/promises';
import {join, resolve} from 'node:path';
import {isolated, run} from './common.mjs';

const count = 256;
const projectID = 'streams';
let stage = 'setup';
try {
  const exe = resolve(process.argv[2]);
  await isolated('agents', async ({dir, env, project}) => {
    const root = join(project, 'memory');
    await mkdir(root);
    await writeFile(join(root, 'local.md'), 'Synthetic project note');
    async function invoke(args, input = '') {
      const child = await run(exe, ['--state-dir', join(dir, 'state'), '--json', 'memory',
        ...args, '--project', projectID], {env, cwd: project, input, timeout: 120000});
      assert.equal(child.code, 0);
      return child.stdout.trim().split(/\r?\n/).map(line => JSON.parse(line));
    }
    const [{root: {id}}] = await invoke(['root','add','--harness','dsh','--path',root]);
    await invoke(['scan']);
    const status = async () => (await invoke(['load-status','--authenticated-only']))[0].items[0];
    const {memory_id, source_id, version, binding_position} = await status();
    async function authorize() {
      const {publicKey, privateKey} = generateKeyPairSync('ed25519');
      const hex = publicKey.export({type:'spki',format:'der'}).subarray(-32).toString('hex');
      const [{agent:{agent_id}}] = await invoke(['agent','grant','--root',id,'--public-key',hex]);
      const lines = [];
      for (let sequence = 1; sequence <= count; ++sequence) {
        const report = {schema_version:1, producer:'external', session_id:randomUUID(),
          observations:[{memory_id,source_id,version,binding_position,kind:'tool-read'}]};
        const payload = JSON.stringify({schema_version:1,project:projectID,agent_id,sequence,report});
        const signature = sign(null, Buffer.from('chm-evidence-v1\n' + payload), privateKey);
        const line = JSON.stringify({payload,signature:signature.toString('hex')});
        lines.push(line, line);
      }
      return {agent_id, lines};
    }
    const first = await authorize();
    const second = await authorize();
    stage = 'concurrent-streams';
    const workers = await Promise.allSettled([first, second].map(async agent => {
      const replies = await invoke(['evidence','serve'], agent.lines.join('\r\n') + '\r\n');
      assert.equal(replies.length, count * 2);
      for (const [i, row] of replies.entries()) {
        assert.equal(row.receipt.inserted, i % 2 === 0 ? 1 : 0);
        if (i % 2) assert.equal(row.receipt.session_ref, replies[i-1].receipt.session_ref);
      }
    }));
    assert(workers.every(w => w.status === 'fulfilled'));
    stage = 'restart';
    const [{items}] = await invoke(['agent','list']);
    assert.equal(items.length, 2);
    assert(items.every(agent => agent.last_seq === count));
    for (const agent of [first,second]) {
      const [retry] = await invoke(['evidence','submit'], agent.lines.at(-1));
      assert.equal(retry.receipt.inserted, 0);
    }
    assert.equal((await status()).authenticated_sessions, 2 * count);
    stage = 'revoke';
    await invoke(['agent','revoke','--agent',first.agent_id]);
    assert.equal((await status()).authenticated_sessions, count);
  });
  console.log(JSON.stringify({agents:2,streamLines:4*count,inserted:2*count,
    duplicateLines:2*count,restartRetries:2,activeAfterRevocation:count,passed:true}));
} catch {
  console.error(JSON.stringify({stage,passed:false}));
  process.exitCode = 1;
}
