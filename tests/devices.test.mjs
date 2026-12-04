// node --test tests/
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import {
  DEFAULT_INSTANCES, buildIndex, matchNote, portMatches, learnInstance, connectedInstances, pickDefaultInstance, shouldRemindPermission,
} from '../src/js/devices.js';

const load = id => JSON.parse(readFileSync(new URL(`../src/layouts/${id}.json`, import.meta.url)));
const layouts = { fm1: load('fm1'), 'smc-pad-pocket': load('smc-pad-pocket') };

test('FM-1 has all 55 inputs once', () => {
  const notes = [];
  for (const c of layouts.fm1.controls) {
    if (c.inactive) continue;
    if (c.kind === 'knob') notes.push(c.noteCw, c.noteCcw); else notes.push(c.note);
  }
  assert.equal(notes.length, 55);
  assert.equal(new Set(notes).size, 55);
});

test('FM-1 button, key and knob are found', () => {
  const inst = [...DEFAULT_INSTANCES];
  const idx = buildIndex(inst, layouts);
  assert.equal(matchNote(inst, layouts, idx, 'FM-1', 1, 41).control.label, 'FX');
  assert.equal(matchNote(inst, layouts, idx, 'FM-1', 1, 60).control.label, 'C4');
  const knob = matchNote(inst, layouts, idx, 'FM-1', 1, 97);
  assert.equal(knob.control.label, 'KNOB1');
  assert.equal(knob.dir, 'ccw');
});

test('a second SMC-PAD with other notes is unmatched, then learned', () => {
  let inst = [...DEFAULT_INSTANCES];
  let idx = buildIndex(inst, layouts);
  const port = 'SINCO SMC-PAD Pocket-Master';
  assert.equal(matchNote(inst, layouts, idx, port, 10, 36).instance.id, 'smc-1');
  const miss = matchNote(inst, layouts, idx, port, 10, 52);
  assert.equal(miss.unmatchedLayout.id, 'smc-pad-pocket');
  inst = [...inst, learnInstance(inst, layouts['smc-pad-pocket'], 10, 52)];
  idx = buildIndex(inst, layouts);
  const hit = matchNote(inst, layouts, idx, port, 10, 55);
  assert.equal(hit.instance.name, 'SMC-PAD Pocket 2');
  assert.equal(hit.control.label, 'Pad 4');
});

test('unknown ports are ignored and the Private port is not the Master', () => {
  const inst = [...DEFAULT_INSTANCES];
  const idx = buildIndex(inst, layouts);
  assert.equal(matchNote(inst, layouts, idx, 'T16+3', 1, 36), null);
  assert.equal(matchNote(inst, layouts, idx, 'SINCO SMC-PAD Pocket-Private', 10, 36), null);
});

test('connected: two SMC ports light two instances', () => {
  const inst = [...DEFAULT_INSTANCES, { id: 'smc-2', layout: 'smc-pad-pocket', name: 'x', shift: 16, channel: null }];
  const ports = [{ name: 'FM-1' }, { name: 'SINCO SMC-PAD Pocket-Master' }, { name: 'SINCO SMC-PAD Pocket-Master' }];
  assert.deepEqual([...connectedInstances(inst, layouts, ports)].sort(), ['fm1', 'smc-1', 'smc-2']);
  assert.deepEqual([...connectedInstances(inst, layouts, ports.slice(0, 2))].sort(), ['fm1', 'smc-1']);
});

test('default device: FM-1 first, else SMC-PAD, else the first one', () => {
  const inst = [...DEFAULT_INSTANCES, { id: 'smc-2', layout: 'smc-pad-pocket', name: 'x', shift: 16, channel: null }];
  assert.equal(pickDefaultInstance(inst, new Set(['fm1', 'smc-1'])).id, 'fm1');
  assert.equal(pickDefaultInstance(inst, new Set(['smc-2'])).id, 'smc-2');
  assert.equal(pickDefaultInstance(inst, new Set(['smc-1', 'smc-2'])).id, 'smc-1');
  assert.equal(pickDefaultInstance(inst, new Set()).id, 'fm1');
  const smcFirst = [inst[1], inst[0]];
  assert.equal(pickDefaultInstance(smcFirst, new Set(['smc-1', 'fm1'])).id, 'fm1');
});

test('permission reminder: re-opens at most once per launch after dismissal', () => {
  // Already trusted: never remind.
  assert.deepEqual(
    shouldRemindPermission({ trusted: true, modalOpen: false, dismissed: true, reminded: false }),
    { show: false, reminded: false },
  );
  // Modal is still open (not dismissed yet): do not remind.
  assert.deepEqual(
    shouldRemindPermission({ trusted: false, modalOpen: true, dismissed: false, reminded: false }),
    { show: false, reminded: false },
  );
  // After "あとで" (dismissed: true), the first action or "試す" re-opens the modal once.
  const first = shouldRemindPermission({ trusted: false, modalOpen: false, dismissed: true, reminded: false });
  assert.deepEqual(first, { show: true, reminded: true });
  // Any subsequent action in the same launch does not re-open it again.
  const second = shouldRemindPermission({ trusted: false, modalOpen: false, dismissed: true, reminded: first.reminded });
  assert.deepEqual(second, { show: false, reminded: true });
});

test('SMC-PAD port names on macOS and Windows', () => {
  const smc = layouts['smc-pad-pocket'];
  assert.equal(portMatches(smc, 'SINCO SMC-PAD Pocket-Master'), true);
  assert.equal(portMatches(smc, 'SINCO SMC-PAD Pocket-Private'), false);
  assert.equal(portMatches(smc, 'SMC-PAD Pocket'), true);
  assert.equal(portMatches(smc, '2- SMC-PAD Pocket'), true);
  assert.equal(portMatches(smc, '10- SMC-PAD Pocket'), true);
  assert.equal(portMatches(smc, 'MIDIIN2 (SMC-PAD Pocket)'), false);
  assert.equal(portMatches(smc, 'MIDIIN3 (SMC-PAD Pocket)'), false);
  assert.equal(portMatches(layouts.fm1, 'FM-1 Midi'), true);
});
