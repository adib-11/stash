import { test } from 'node:test';
import assert from 'node:assert/strict';
import { highlight, releaseStatus } from '../src/developer.ts';

test('highlighting preserves code as text and bounds the node count', () => {
  const code = '  const π = "<img onerror=bad>"; // ভাষা\n' + 'return 1;'.repeat(5000);
  const tokens = highlight(code);
  assert.equal(tokens.map(t=>t.text).join(''),code);
  assert.ok(tokens.some(t=>t.kind==='string' && t.text.includes('<img')));
  assert.ok(tokens.some(t=>t.kind==='keyword'));
  assert.ok(tokens.length<=1202);
});
test('stale versions and dismissed updates are independent', () => {
  const notes = {days:1,version:"v1"};
  const cached = {latest:"v2",checked:1,dismissed:"v2"};
  assert.deepEqual(releaseStatus(notes,cached,86401),{stale:true,alert:false});
  assert.deepEqual(releaseStatus(notes,{...cached, latest:"v3"},100),{stale:false,alert:true});
  assert.equal(releaseStatus(notes,{...cached,error:"Rate limited"},100).stale,true);
  assert.equal(releaseStatus(notes,{...cached,latest:"v1"},100).alert,false);
  assert.equal(releaseStatus({...notes,days:0},{latest:"v3"},100).alert,false);
});
test('keywords respect identifiers, quoted punctuation and comments', () => {
  const code = 'const returnValue = 3.14; "let //"; # fn';
  assert.deepEqual(highlight(code).filter(t=>t.kind).map(t=>[t.kind,t.text]), [
    ['keyword','const'], ['number','3.14'], ['string','"let //"'], ['comment','# fn']
  ]);
});
