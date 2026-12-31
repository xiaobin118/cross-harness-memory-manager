import assert from 'node:assert/strict';
import {verify} from '../outcome-check.mjs';
import {evaluate} from '../sequence-check.mjs';

export const arms = ['off','hints','model','explicit'];

export function judge(task,row) {
  const {needed,hintOnly,type,expected} = task;
  const passed = row.error === null && verify(type,row.actual,expected);
  const source = hintOnly ? null : needed;
  const evidence = !needed || (hintOnly ? row.visible.includes(needed) : row.expanded === needed);
  const unnecessary = row.expanded !== null && row.expanded !== source;
  return {passed,unnecessary,missing:!!source && row.expanded !== source,
    grounded:passed && evidence && !unnecessary};
}

export function summarize(tasks,rows) {
  const index = new Map(tasks.map(t => [t.id,t]));
  assert.equal(rows.length,tasks.length*arms.length);
  assert.equal(index.size,tasks.length);
  return Object.fromEntries(arms.map(arm => {
    const group = rows.filter(r => r.arm === arm);
    assert.equal(group.length,tasks.length);
    assert.equal(new Set(group.map(r => r.id)).size,tasks.length);
    const scores = group.map(r => judge(index.get(r.id),r));
    const count = key => scores.filter(s => s[key]).length;
    const sum = key => group.reduce((total,r) => total+r[key],0);
    const times = group.map(r => r.ms).sort((a,b) => a-b);
    const p = n => times[Math.ceil(times.length*n)-1];
    return [arm,{passed:count('passed'),grounded:count('grounded'),missing:count('missing'),
      unnecessary:count('unnecessary'),reads:group.filter(r => r.expanded).length,
      errors:group.filter(r => r.error).length,calls:sum('calls'),
      prompt_tokens:sum('prompt_tokens'),completion_tokens:sum('completion_tokens'),
      p50:p(.5),p95:p(.95)}];
  }));
}

export function score(cases,results) {
  return Object.fromEntries(['raw','ordered'].map(arm => [arm,scoreArm(cases,results,arm)]));
}

export function scoreArm(cases,results,arm) {
  assert.equal(results.length,cases.length);
  const summary = {passed:0,grounded:0,reads:0,unnecessary:0,unexpected_hints:0,errors:0,tokens:0};
  for (const [i,{id,mode,expected}] of cases.entries()) {
    assert.equal(results[i].id,id);
    const row = results[i][arm];
    const {passed} = evaluate(row.actual,expected);
    const supported = row.delivered === mode && (mode !== 'copy' || arm === 'raw'
      || evaluate({steps:row.evidence},expected).passed);
    summary.errors += Number(!!row.error);
    summary.passed += Number(!row.error && passed);
    summary.grounded += Number(!row.error && passed && supported);
    summary.unexpected_hints += Number(mode === 'override' && row.delivered !== 'override');
    summary.reads += Number(row.delivered === 'copy');
    summary.unnecessary += Number(row.delivered === 'copy' && mode !== 'copy');
    summary.tokens += row.prompt_tokens+row.completion_tokens;
  }
  return summary;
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
