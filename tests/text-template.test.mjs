import test from 'node:test';
import assert from 'node:assert/strict';
import { expandTextTemplate, hasDateTimeToken } from '../src/js/text-template.js';

test('expandTextTemplate expands datetime tokens and keeps unknown braces', () => {
  const fixed = new Date(2026, 11, 4, 19, 5, 9);
  assert.equal(expandTextTemplate('{datetime}.psd', fixed), '2026-12-04_19-05-09.psd');
  assert.equal(expandTextTemplate('{date} / {time}', fixed), '2026-12-04 / 19-05-09');
  assert.equal(
    expandTextTemplate('sketch_{yyyy}{MM}{dd}_{HH}{mm}{ss}', fixed),
    'sketch_20261204_190509',
  );
  assert.equal(
    expandTextTemplate('plain {unknown} {unclosed', fixed),
    'plain {unknown} {unclosed',
  );
  assert.equal(expandTextTemplate('{{{date}}}', fixed), '{{2026-12-04}}');
});

test('hasDateTimeToken detects known placeholders only', () => {
  assert.equal(hasDateTimeToken('{datetime}.psd'), true);
  assert.equal(hasDateTimeToken('foo_{yyyy}'), true);
  assert.equal(hasDateTimeToken('plain text'), false);
  assert.equal(hasDateTimeToken('{unknown}'), false);
});
