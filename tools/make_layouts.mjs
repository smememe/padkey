// Generates the built-in device layouts in src/layouts/ (run: node tools/make_layouts.mjs).
// A layout is plain data (shapes + controls), so a future layout editor can produce the same format.
//
// FM-1: geometry follows web/src/fm1layout.js in smememe/fm1-macropad-patch (title row removed).
// SMC-PAD Pocket: drawn from the published size (about 105.6 x 106.7 mm) and the measured pads
// (19.4 mm square, 4 mm apart). Which corner is Pad 1 is not confirmed yet.

import { writeFileSync, mkdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const OUT = join(dirname(fileURLToPath(import.meta.url)), '..', 'src', 'layouts');

function fm1() {
  const dy = -40; // the original drawing starts below a title row
  const shapes = [
    { type: 'rect', x: 20, y: 48 + dy, w: 960, h: 520, r: 28, style: 'body' },
    { type: 'rect', x: 235, y: 70 + dy, w: 170, h: 170, r: 12, style: 'dashed' },
    { type: 'text', x: 320, y: 155 + dy, text: 'display', size: 13, style: 'sub' },
    { type: 'rect', x: 455, y: 170 + dy, w: 505, h: 150, r: 14, style: 'group' },
    { type: 'rect', x: 38, y: 340 + dy, w: 924, h: 215, r: 18, style: 'group' },
  ];
  const controls = [];
  const knob = (x, y, name, cw, ccw) =>
    controls.push(cw == null
      ? { id: 'knob.' + name, kind: 'knob', label: name, x, y: y + dy, r: 17, inactive: true }
      : { id: 'knob.' + name, kind: 'knob', label: name, x, y: y + dy, r: 17, noteCw: cw, noteCcw: ccw });
  knob(80, 110, 'MASTER', null, null);
  knob(170, 110, 'SELECT', 87, 95);
  knob(80, 205, 'PRESETS', 93, 101);
  knob(170, 205, 'ALGORITHM', 88, 96);
  [560, 665, 770, 875].forEach((x, i) => knob(x, 110, 'KNOB' + (i + 1), 89 + i, 97 + i));

  [['OCT−', 39], ['OCT+', 40]].forEach(([label, note], i) =>
    controls.push({ id: 'btn.' + label, kind: 'button', label, x: 55 + i * 75, y: 262 + dy, w: 62, h: 30, r: 6, note }));

  const BUTTONS = ['FX', 'SEL', 'ENV', 'LFO', 'EDIT', 'GLO', 'HOME', 'SAVE', 'ARP', 'SEQ', 'PLAY/STOP', 'REC'];
  BUTTONS.forEach((label, k) => {
    const col = k % 6, row = Math.floor(k / 6);
    controls.push({ id: 'btn.' + label, kind: 'button', label, x: 470 + col * 81, y: 182 + row * 68 + dy, w: 70, h: 36, r: 6, note: 41 + k });
  });

  const NAMES = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];
  const keyName = n => NAMES[n % 12] + (Math.floor(n / 12) - 1);
  const kw = 56, x0 = 52, wx = {};
  let i = 0;
  for (let n = 53; n < 80; n++) {
    if (![0, 2, 4, 5, 7, 9, 11].includes(n % 12)) continue;
    const xw = x0 + i++ * kw; wx[n] = xw;
    controls.push({ id: 'key.' + n, kind: 'key', label: keyName(n), x: xw + 6, y: 450 + dy, w: kw - 12, h: 92, r: 20, note: n });
  }
  for (let n = 53; n < 80; n++) {
    if (![1, 3, 6, 8, 10].includes(n % 12)) continue;
    const xb = wx[n - 1] + kw / 2;
    controls.push({ id: 'key.' + n, kind: 'key', label: keyName(n), x: xb + 10, y: 352 + dy, w: kw - 20, h: 84, r: 18, note: n });
  }
  return {
    format: 'padkey-layout', version: 1,
    id: 'fm1', name: 'FM-1', maker: 'M-VAVE',
    note: 'Needs the FM-1 Macropad Patch firmware (github.com/smememe/fm1-macropad-patch).',
    match: { port: 'FM-1', channel: 1 },
    width: 1000, height: 540, shapes, controls,
  };
}

function smcPadPocket() {
  const S = 5; // px per mm
  const bodyW = 105.6 * S, bodyH = 106.7 * S, pad = 19.4 * S, gap = 4 * S;
  const grid = 4 * pad + 3 * gap;
  const m = 24; // margin around the body
  const ox = m + (bodyW - grid) / 2, oy = m + (bodyH - grid) / 2;
  const round = v => Math.round(v * 10) / 10;
  const controls = [];
  for (let k = 0; k < 16; k++) {
    // Assumed: Pad 1 bottom-left, left to right, bottom row first (to be checked on the unit).
    const col = k % 4, rowFromBottom = Math.floor(k / 4);
    controls.push({
      id: 'pad.' + (k + 1), kind: 'pad', label: 'Pad ' + (k + 1),
      x: round(ox + col * (pad + gap)), y: round(oy + (3 - rowFromBottom) * (pad + gap)),
      w: round(pad), h: round(pad), r: 4, note: 36 + k,
    });
  }
  return {
    format: 'padkey-layout', version: 1,
    id: 'smc-pad-pocket', name: 'SMC-PAD Pocket', maker: 'M-VAVE / SINCO',
    note: 'Notes are the factory Presets 1 (36-51). A unit set to other notes is matched with noteShift.',
    match: { port: 'SMC-PAD Pocket-Master', channel: 10 },
    width: round(bodyW + 2 * m), height: round(bodyH + 2 * m),
    shapes: [{ type: 'rect', x: m, y: m, w: round(bodyW), h: round(bodyH), r: 30, style: 'body' }],
    controls,
  };
}

mkdirSync(OUT, { recursive: true });
for (const layout of [fm1(), smcPadPocket()]) {
  const file = join(OUT, layout.id + '.json');
  writeFileSync(file, JSON.stringify(layout, null, 1) + '\n');
  console.log('wrote', file, layout.controls.length, 'controls');
}
