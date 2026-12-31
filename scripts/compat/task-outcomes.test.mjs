import assert from 'node:assert/strict';
import {test} from 'node:test';
import {readFile} from 'node:fs/promises';
import {judge,summarize,tasks} from './task-outcomes.mjs';

test('a correct guess without a requested read does not count as grounded',async () => {
  const cases = await tasks();
  const source = cases.find(t => t.needed && !t.hintOnly);
  const hints = cases.find(t => t.hintOnly);
  const row = {error:null,actual:source.expected,expanded:null,visible:[source.needed]};
  assert.deepEqual(judge(source,row),{passed:true,missing:true,unnecessary:false,grounded:false});
  assert.ok(judge(source,{...row,expanded:source.needed}).grounded);
  const wrong = judge(source,{...row,expanded:'style'});
  assert.ok(wrong.missing && wrong.unnecessary && !wrong.grounded);
  const hintRow = {...row,actual:hints.expected,visible:[hints.needed]};
  assert.ok(judge(hints,hintRow).grounded);
  assert.ok(judge(hints,{...hintRow,expanded:hints.needed}).unnecessary);
  assert.ok(!judge(hints,{...hintRow,error:'timeout'}).passed);
});

test('frozen tasks and measured artifacts can be independently replayed',async () => {
  for (const [name,extra] of [['first',false],['after',false],['extra',true]]) {
    const data = JSON.parse(await readFile(new URL('../../docs/outcome-'+name+'.json',import.meta.url),'utf8'));
    const cases = await tasks(extra);
    assert.deepEqual(summarize(cases,data.rows),data.summary);
    assert.throws(() => summarize(cases,data.rows.slice(1)));
    for (const row of data.rows) {
      assert.ok(row.visible.every(key => ['math','queue','react','style'].includes(key)));
      if (row.expanded) assert.ok(row.visible.includes(row.expanded));
      if (row.arm === 'off' || name === 'first') assert.equal(row.visible.length,0);
      if (row.arm === 'hints') assert.equal(row.expanded,null);
      if (row.arm === 'explicit' && name !== 'first') {
        const t = cases.find(t => t.id === row.id);
        assert.deepEqual(row.visible,t.needed ? [t.needed] : []);
        assert.equal(row.expanded,t.hintOnly ? null : t.needed);
      }
    }
  }
});
