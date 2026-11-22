import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { KEY_LABELS, shortcutText } from '../src/js/keys.js';

test('the key set matches the Rust key map', () => {
  const rust = readFileSync(new URL('../src-tauri/src/keymap.rs', import.meta.url), 'utf8');
  const start = rust.indexOf('const MAC_CODES');
  const table = rust.slice(start, rust.indexOf('];', start));
  const rustKeys = [...table.matchAll(/\("([A-Za-z0-9]+)", 0x/g)].map(m => m[1]).sort();
  assert.deepEqual(Object.keys(KEY_LABELS).sort(), rustKeys);
});

test('shortcut text', () => {
  assert.equal(shortcutText({ key: 'KeyZ', mods: ['cmd', 'shift'] }), '⇧⌘Z');
  assert.equal(shortcutText({ key: 'AltLeft', mods: [] }), '⌥');
  assert.equal(shortcutText({ key: 'AltLeft', mods: ['alt', 'cmd'] }), '⌘⌥');
  assert.equal(shortcutText(null), '');
});
