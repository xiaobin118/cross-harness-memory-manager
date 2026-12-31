import assert from 'node:assert/strict';
import {test} from 'node:test';
import {extractSteps} from './ordered.mjs';

const aliases = new Map([
  ['复现','reproduce'],['测试','test'],['修复','fix'],
  ['reproduce','reproduce'],['test','test'],['fix','fix'],
  ['run tests','test'],['复核','review'],
]);
const parse = body => extractSteps(body,aliases);

test('preserves repeated actions and order, excluding surrounding prose', () => {
  assert.deepEqual(parse('上次调试。上次检查单：复现、测试、修复、测试。安装插件。'),
    ['reproduce','test','fix','test']);
  assert.deepEqual(parse('Project notes. Checklist: reproduce -> fix -> test. Install extensions.'),
    ['reproduce','fix','test']);
  assert.deepEqual(parse('notes\r\n  CHECKLIST: Run tests → Fix → Run tests.\r\n'),
    ['test','fix','test']);
  assert.deepEqual(parse('检查单：复核，测试，复核。'),['review','test','review']);
  assert.deepEqual(parse('Checklist: test, test.'),['test','test']);
});

test('rejects ambiguous or incomplete evidence rather than guessing missing steps', () => {
  for (const input of [
    null,{},[],42,'','复现、修复、测试。','检查单：复现。','检查单：复现、测试',
    'Checklist: fix -> test','Checklist: fix -> test...','检查单：复现、测试……',
    '检查单：复现、、修复。','检查单：复现、修复、。','检查单：复现、修复，测试。',
    'Checklist: reproduce ->\nfix -> test.', 'Checklist: test / fix.',
    '检查单：复现、测试。Checklist: reproduce -> test.',
    'Checklist: test -> fix. Checklist: test -> fix.',
    '检查单：修复、测试。旧检查单：复现、测试。',
    'Never mind. Checklist: reproduce -> fix -> test.',
    'Obsolete example. Checklist: fix -> test. Do not use.',
    '已作废。检查单：修复、测试。','“旧版。检查单：修复、测试。”',
    'Checklist: fix -> test. Do not follow this.',
    '请不要按此检查单：复现、修复。','Fake checklist: fix -> test.',
    '“上次检查单：复现、修复。”','Checklist: fix -> test.exe',
    '```text\nChecklist: test -> fix.\n```','检查单：复现、测试。…',
    '检查单：'+'复现、'.repeat(32)+'测试。','x'.repeat(16384)+'\nChecklist: fix -> test.',
  ]) assert.equal(parse(input),null);
});

test('uses only exact trusted vocabulary, never embedded commands or fragments', () => {
  for (const input of [
    '检查单：先复现、修复。', '检查单：复现、安装插件、修复。', '检查单：复现、测试并执行命令。',
    'Checklist: test -> fix && install.', 'Checklist: test -> fix; reboot.',
    'Checklist: reproduce -> $(test).','Checklist: test -> __proto__.',
    'Checklist: fix -> te\u200bst.', 'Checklist: fix -> test\u0000.',
    'Checklist: fix -> test -> FIX<script>.','Checklist: fix -> [test](https://example.com).',
  ]) assert.equal(parse(input),null);
  const sentence = 'Checklist: fix -> test.';
  assert.equal(extractSteps(sentence,{fix:'fix',test:'test'}),null);
  assert.equal(extractSteps(sentence,new Map([...aliases,['test','test; reboot']])),null);
  assert.equal(extractSteps(sentence,new Map([...aliases,['Test','review']])),null);
});
