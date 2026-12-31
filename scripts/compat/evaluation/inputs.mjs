import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFile} from 'node:fs/promises';
import {outcomeDetails} from '../intent-fixture.mjs';

export async function tasks(extra=false) {
  const filename = extra ? '../outcomes-extra.json' : '../outcomes.json';
  const raw = (await readFile(new URL(filename,import.meta.url),'utf8')).replaceAll('\r\n','\n');
  assert.equal(createHash('sha256').update(raw).digest('hex'),
    extra ? 'd74deb4f454239d7b3f2f4489c6ceadb30d9d167e6a27d5e3791aeaf0815b1fb' :
    '4ff3c244820e27196bc09f4e92a46ccf6b9d56c6c5900f66d4f781e5a99d7e39');
  return JSON.parse(raw);
}

export async function cases() {
  const raw = (await readFile(new URL('../sequence-cases.json',import.meta.url),'utf8')).replaceAll('\r\n','\n');
  assert.equal(createHash('sha256').update(raw).digest('hex'),
    'ab765471b87e16aed1c0d723a60eab7851da6ee288005eb787f13d296ce3c102');
  const old = [...await tasks(),...await tasks(true)].filter(t => t.type === 'workflow' && t.needed && !t.hintOnly);
  return [...JSON.parse(raw),...old.map(t => ({...t,record:outcomeDetails.react,mode:'copy'}))];
}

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

export async function currentCases() {
  const raw = (await readFile(new URL('../current-cases.json',import.meta.url),'utf8')).replaceAll('\r\n','\n');
  assert.equal(createHash('sha256').update(raw).digest('hex'),
    '323bb74216ba6537621f783f56fe997f522175f1f5d91fa4f98520e8cf1eb27d');
  return [...(await cases()).filter(t => t.mode !== 'copy'),...JSON.parse(raw)];
}
