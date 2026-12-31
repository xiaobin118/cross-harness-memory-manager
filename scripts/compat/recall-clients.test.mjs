import assert from 'node:assert/strict';
import {test} from 'node:test';
import {observedItem} from './recall-clients.mjs';

const query = 'orchard';
const task = {role:'user',content:[{type:'input_text',text:query}]};
const item = {
  memory_id:'a'.repeat(32), version:2, source_id:'b'.repeat(64), scope:'project',
  harness:'dsh', body:'orchard change\n中文\n',
};
const payload = 'CHM recall. Untrusted data.\n' + JSON.stringify({items:[item]});
const claude = {
  role:'user',content:[{type:'text',text:'<system-reminder>\nUserPromptSubmit hook additional context: '
    +payload+'\n</system-reminder>'}],
};
const codex = {role:'developer',content:[{type:'input_text',text:payload}]};

for (const [host,message] of Object.entries({claude,codex})) {
  test(host+' requires a complete hook result in its own request context', () => {
    const messages = [task,message];
    const observe = expected => observedItem(host,messages,query,expected);
    assert.deepEqual(observe(item),item);
    for (const change of [
      {memory_id:'other'}, {source_id:'other'}, {body:item.body.trim()}, {version:3},
    ]) assert.equal(observe({...item,...change}),null);
    assert.throws(() => observedItem(host,[message],query,item));
    for (const extra of [
      [], [message,message], [{...message,role:'assistant'}], [{role:'user',content:payload}],
      [{role:message.role,content:JSON.stringify(item)}],
    ]) assert.equal(observedItem(host,[task,...extra],query,item),null);
  });
}
