// Hold user text and the project hint fixed. Swap only the saved checklist
// within each language and require both distinct answers for credit.
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {isolated} from './common.mjs';
import {sha256,withLocalModel} from './local-model.mjs';
import {cases,pair,score} from './sequence-trial.mjs';

export async function contrasts() {
  const inputs = await cases();
  return [2,3,0,1].map((other,i) => {
    const original = inputs[i];
    const {id,record,expected} = inputs[other];
    assert.equal(original.mode,'copy');
    assert.notDeepEqual(original.expected,expected);
    return [original,{...original,id:original.id+'-'+id,record,expected}];
  });
}

export function bothCorrect(groups,rows) {
  assert.equal(rows.length,groups.length*2);
  const totals = {raw:0,ordered:0};
  for (const [i,group] of groups.entries()) {
    const result = score(group,rows.slice(i*2,i*2+2));
    for (const arm of Object.keys(totals)) totals[arm] += Number(result[arm].grounded === 2);
  }
  return totals;
}

async function run() {
  assert.equal(process.argv.length,5);
  const [chm,exe,model] = process.argv.slice(2).map(path => resolve(path));
  const groups = await contrasts();
  const rows = [];
  const server_sha256 = await sha256(exe);
  const model_sha256 = await sha256(model);
  await isolated('checklist-swap',paths => withLocalModel(paths,exe,model,async ask => {
    for (const [i,group] of groups.entries()) {
      const measured = [];
      for (const item of i%2 ? [...group].reverse() : group) {
        const result = await pair(chm,item,ask,measured.length%2);
        measured.push({id:item.id,...result});
      }
      if (i%2) measured.reverse();
      rows.push(...measured);
      console.error('Measured '+(i+1)+' contrasts');
    }
  }));
  return {platform:process.platform,node:process.version,server_sha256,model_sha256,
    both_correct:bothCorrect(groups,rows),summary:score(groups.flat(),rows),rows};
}

if (import.meta.main) {
  try { console.log(JSON.stringify(await run(),null,2)); }
  catch { console.error('Checklist swap stopped');process.exitCode = 1; }
}
