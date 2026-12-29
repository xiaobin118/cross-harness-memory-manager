// node scripts/compat/feedback-upgrade.mjs <M4 chm> <M5 chm> <current chm>
import assert from 'node:assert/strict';
import {randomUUID} from 'node:crypto';
import {cp, mkdir, rename, writeFile} from 'node:fs/promises';
import {join, resolve} from 'node:path';
import {DatabaseSync} from 'node:sqlite';
import {isolated, run} from './common.mjs';

const versions = process.argv.slice(2).map(path => resolve(path));
assert.equal(versions.length,3);
const current = versions[2];
let stage = 'init';

async function check(old, schema) {
  return isolated('upgrade', async ({dir,env,project}) => {
    const state = join(dir,'state');
    const root = join(project,'notes');
    const backup = join(dir,'backup');
    const status = ['load-status','--project','demo'];
    async function cli(exe, args, input='', rejected=false) {
      const result = await run(exe,['--state-dir',state,'--json','memory',...args],{env,cwd:project,input});
      if (rejected) {
        assert.equal(result.code,1);
        assert.equal(JSON.parse(result.stderr).error,'database-incompatible');
        return;
      }
      assert.equal(result.code,0);
      return JSON.parse(result.stdout);
    }
    function verifySchema(expected) {
      const db = new DatabaseSync(join(state,'memory.sqlite3'),{readOnly:true});
      try {
        assert.equal(db.prepare('PRAGMA user_version').get().user_version,expected);
        assert.equal(db.prepare('PRAGMA quick_check').get().quick_check,'ok');
      } finally {
        db.close();
      }
    }
    stage = 'seed-v'+schema;
    await mkdir(root);
    await writeFile(join(root,'example.md'),'Synthetic migration note');
    const {root:{id}} = await cli(old,['root','add','--harness','dsh','--project','demo','--path',root]);
    await cli(old,['scan']);
    const {items:[{memory_id,source_id,version,binding_position}]} = await cli(old,status);
    const report = JSON.stringify({schema_version:1,producer:'external',session_id:randomUUID(),
      observations:[{memory_id,source_id,version,binding_position,kind:'tool-read'}]});
    const record = ['evidence','record','--project','demo'];
    if (schema===5) assert.equal((await cli(old,record,report)).receipt.inserted,1);
    const before = await cli(old,status);
    const audit = await cli(old,['audit']);
    verifySchema(schema);
    // All CLI processes have exited. Copy the entire directory, including
    // the ingress database and vault. No per-file rollback of live state.
    await cp(state,backup,{recursive:true,errorOnExist:true,force:false});
    stage = 'upgrade-v'+schema;
    const {items} = await cli(current,status);
    verifySchema(7);
    assert.equal(items.length,1);
    const item = items[0];
    assert.equal(item.root_id,id);
    assert.equal(item.source_id,source_id);
    assert.equal(item.memory_id,memory_id);
    assert.equal(item.version,version);
    assert.equal(item.binding_position,binding_position);
    assert.equal(item.recorded_sessions,schema===5 ? 1 : 0);
    assert.equal(item.authenticated_sessions,0);
    assert.equal(item.tool_read,schema===5 ? 'reported' : 'unknown');
    assert.equal((await cli(current,[...status,'--authenticated-only'])).items[0].tool_read,'unknown');
    assert.deepEqual(await cli(current,['audit']),audit);
    assert.equal((await cli(current,record,report)).receipt.inserted,schema===5 ? 0 : 1);
    await cli(old,status,'',true);
    verifySchema(7);
    stage = 'restore-v'+schema;
    await rename(state,join(dir,'upgraded'));
    await rename(backup,state);
    verifySchema(schema);
    assert.deepEqual(await cli(old,status),before);
    assert.deepEqual(await cli(old,['audit']),audit);
    await writeFile(join(root,'example.md'),'Synthetic updated note');
    await cli(old,['scan']);
    assert.equal((await cli(old,status)).items[0].version,version+1);
    return {from:schema,to:7,historyPreserved:true,oldReaderRefused:true,
      restoredStatusAndAudit:true,restoredScanAdvanced:true};
  });
}

try {
  const migrations = [await check(versions[0],4),await check(versions[1],5)];
  console.log(JSON.stringify({migrations,passed:true}));
} catch {
  console.error(JSON.stringify({stage,passed:false}));
  process.exitCode = 1;
}
