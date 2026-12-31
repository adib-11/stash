import { test } from 'node:test';
import assert from 'node:assert/strict';
import { fromText, toText } from '../src/rules.ts';

test('smart collection rules survive a round trip', () => {
  for (const text of ['tag:machine learning', 'is:unread', 'no:preview', 'after:2025-01-01', 'type:Video',
    'type:unusual', 'duration:<10m', 'plain words', 'tag:rust is:unread', 'meta:Language Rust'])
    assert.equal(toText(fromText(text)), text);
  assert.deepEqual(fromText('tag:rust'), {field:'tag', value:'rust'});
  assert.deepEqual(fromText('tag:rust is:unread'), {field:'search', value:'tag:rust is:unread'});
});

test('typed values stay inside their field', () => {
  assert.equal(toText({field:'site', value:' https://example.org/page '}), 'site:example.org');
  assert.equal(toText({field:'note', value:'plan: tag:x'}), 'note:plan tag x');
  assert.equal(toText({field:'tag', value:' '}), '');
});
