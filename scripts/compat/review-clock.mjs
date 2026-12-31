// A dry run for owners. No changes to ranking, pins, grants or recall.
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
import {isolated} from './common.mjs';
import {intentFixture} from './intent-fixture.mjs';

// Both views must come from the same owner. Count age from observation:
// even a signed tool read does not re-confirm a user's preference.
export function reviewQueue(cards,curation,intervals,asOf=curation.as_of) {
  assert.ok(Number.isSafeInteger(asOf) && asOf >= curation.as_of);
  const heads = new Map(curation.items.map(i => [i.memory_id,i]));
  return cards.items.flatMap(({memory_id,version,kind}) => {
    const head = heads.get(memory_id);
    if (!head || head.version !== version) return [{memory_id,version,kind,reason:'verify-version'}];
    if (!Object.hasOwn(intervals,kind)) return [];
    const days = intervals[kind];
    assert.ok(Number.isSafeInteger(days) && days > 0 && Number.isSafeInteger(head.observed_at));
    const age = Math.floor((asOf-head.observed_at)/86400);
    return age >= days ? [{memory_id,version,kind,reason:'review',days_overdue:age-days}] : [];
  });
}

async function simulate(lab) {
  const {cli,pins} = await intentFixture(resolve(process.argv[2]),lab);
  const load = async () => (await cli('agent','cards','--project','A')).cards;
  // Model the exercise as short-term progress in memory only.
  const {memory_id,hint} = pins.get('math');
  const cards = await load();
  const current = cards.items.find(i => i.memory_id === memory_id);
  assert.equal(current.kind,'knowledge');
  const samples = cards.items.map(i => i === current ? {...i,kind:'progress'} : i);
  const snapshot = (await cli('agent','curate','--project','A')).curation;
  const before = await cli('audit');
  const intervals = {progress:7,experience:14,preference:30};
  const views = {items:samples};
  const timeline = [];
  for (const day of [0,6,7,13,14,29,30]) {
    const queue = reviewQueue(views,snapshot,intervals,snapshot.as_of+86400*day);
    const kinds = queue.map(i => i.kind).sort();
    assert.deepEqual(kinds,[
      ...(day >= 14 ? ['experience','experience'] : []),
      ...(day >= 30 ? ['preference'] : []),
      ...(day >= 7 ? ['progress'] : []),
    ]);
    assert.ok(!JSON.stringify(queue).includes(hint));
    timeline.push({day,kinds});
  }
  const pinned = structuredClone(snapshot);
  for (const row of pinned.items) Object.assign(row,{pinned:true,last_tool_read_at:snapshot.as_of+29*86400});
  const end = snapshot.as_of+30*86400;
  assert.deepEqual(reviewQueue(views,pinned,intervals,end),reviewQueue(views,snapshot,intervals,end));
  const stale = {items:[{...current,version:2}]};
  assert.equal(reviewQueue(stale,snapshot,intervals)[0].reason,'verify-version');
  assert.deepEqual(await load(),cards);
  assert.deepEqual(await cli('audit'),before);
  return {simulation:true,intervals,timeline};
}

if (import.meta.main) {
  try {
    assert.equal(process.argv.length,3);
    console.log(JSON.stringify(await isolated('review-clock',simulate),null,2));
  } catch {
    console.error('Review simulation failed');
    process.exitCode = 1;
  }
}
