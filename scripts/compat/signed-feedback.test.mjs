import assert from 'node:assert/strict';
import test from 'node:test';
import {readId, verifiedRead} from './signed-feedback.mjs';

const path = '/synthetic/shared.md';
const text = '# Project note\nmarker\n';
const call = {type:'tool_use', name:'Read', id:readId, input:{file_path:path}};
const result = {type:'tool_result', tool_use_id:readId, content:'1\t# Project note\n2\tmarker\n3\t'};
const messages = (calls, results) => [
  {role:'assistant', content:calls}, {role:'user', content:results},
];

test('Claude requires the full, numbered topic from one successful matching Read', () => {
  const check = (calls, results) => verifiedRead(messages(calls, results), path, text);
  assert(check([call], [result]));
  assert(!check([call], [{...result, is_error:true}]));
  assert(!check([call], [{...result, tool_use_id:'another'}]));
  assert(!check([call], [{...result, content:'marker'}]));
  assert(!check([call], [{...result, content:'1\t# Project note\n2\tmarker'}]));
  assert(!check([call], [result, result]));
  assert(!check([{...call, input:{file_path:'/synthetic/MEMORY.md'}}], [result]));
  assert(!check([{...call, name:'Other'}], [result]));
});

test('index, prompt echoes and unfinished calls cannot establish a tool read', () => {
  const prompt = {role:'user', content:[{type:'text', text:'[Note](shared.md)\n' + text}]};
  assert(!verifiedRead([prompt], path, text));
  assert(!verifiedRead([prompt, {role:'assistant', content:[call]}], path, text));
  assert(!verifiedRead(messages([call], [{type:'text', text:result.content}]), path, text));
  assert(!verifiedRead(messages([call], result.content), path, text));
});
