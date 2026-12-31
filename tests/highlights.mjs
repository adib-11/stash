import {test} from 'node:test';
import assert from 'node:assert/strict';
import {matchingHighlights, locate, selectedPassage} from '../src/highlights.ts';

const quote = 'বাংলা 👩‍💻 e\u0301';
const prefix = quote + ' — 😀\n';
const original = {snapshot:'original', text:prefix + quote + ' end'};
const passage = {snapshot:'original',start:prefix.length,quote};

test('the selected occurrence stays bound to its snapshot, not a matching string', () => {
  const changed = {...original,snapshot:'newer'};
  assert.equal(locate(passage,[changed,original]),original);
  assert.equal(locate(passage,[changed]),undefined);
  assert.equal(locate({...passage,detached:true},[original]),undefined);
  assert.equal(locate({...passage,start:1},[original]),undefined);
  assert.equal(locate({...passage,quote:quote.normalize('NFC')},[original]),undefined);
});

test('range spanning inline marks uses the UTF-16 length before selection and rejects outside endpoints', t => {
  const startContainer = {}, endContainer = {};
  const article = {contains:node=>node===startContainer || node===endContainer};
  const range = {
    startContainer, endContainer, startOffset:2,
    toString:()=>quote,
    cloneRange:()=>({
      selectNodeContents:node=>assert.equal(node,article),
      setEnd:(node,offset)=>{assert.equal(node,startContainer);assert.equal(offset,2)},
      toString:()=>prefix
    })
  };
  const selection = {rangeCount:1,isCollapsed:false,getRangeAt:()=>range};
  globalThis.window = {getSelection:()=>selection};
  t.after(()=>{delete globalThis.window});
  assert.deepEqual(selectedPassage(article,original),passage);
  assert.equal(selectedPassage(article,{...original,text:quote}),undefined);
  range.endContainer = {};
  assert.equal(selectedPassage(article,original),undefined);
});

test('PDF and reader filters preserve quotations, including detached selections', () => {
  const h = {quote, annotation:"Résumé", source:"https://example.org/file.pdf", detached:true};
  for (const text of ["É","বাংলা","👩‍💻","réSUMÉ","FILE.PDF"])
    assert.deepEqual(matchingHighlights([h],text),[h]);
  assert.deepEqual(matchingHighlights([h],"unknown"),[]);
});
