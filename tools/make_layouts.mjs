// Generates the built-in device layouts in src/layouts/ (run: node tools/make_layouts.mjs).
// A layout is plain data (shapes + controls), so a future layout editor can produce the same format.
//
// FM-1: real proportions (161.5 x 96.5 mm body, square 8.2 mm buttons), positions after the schematic
// in smememe/fm1-macropad-patch.
// SMC-PAD Pocket: drawn from the published size (about 105.6 x 106.7 mm) and the measured pads
// (19.4 mm square, 4 mm apart). Pad 1 is bottom-left (checked on the unit, 2026-11-22).

import { writeFileSync, mkdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const OUT = join(dirname(fileURLToPath(import.meta.url)), '..', 'src', 'layouts');

function fm1() {
  // Body 161.5 x 96.5 mm (published size) at S px/mm. The 12 buttons are 8.2 mm squares on a
  // 10.2 mm pitch in a 64.7 x 21.7 mm tray (measured for the key cover, 2026-11-05). Other
  // positions follow the schematic in fm1-macropad-patch, stretched to the real proportions.
  const S = 6, M = 20;
  const bodyW = Math.round(161.5 * S), bodyH = Math.round(96.5 * S);
  const shapes = [
    { type: 'rect', x: M, y: M, w: bodyW, h: bodyH, r: 30, style: 'body' },
    { type: 'rect', x: 268, y: 76, w: 228, h: 228, r: 12, style: 'dashed' }, // 38 mm display window (no label)
  ];
  const controls = [];
  const knob = (x, y, name, cw, ccw) =>
    controls.push(cw == null
      ? { id: 'knob.' + name, kind: 'knob', label: name, x, y, r: 20, inactive: true }
      : { id: 'knob.' + name, kind: 'knob', label: name, x, y, r: 20, noteCw: cw, noteCcw: ccw });
  knob(88, 100, 'MASTER', null, null);
  knob(180, 100, 'SELECT', 87, 95);
  knob(88, 210, 'PRESETS', 93, 101);
  knob(180, 210, 'ALGORITHM', 88, 96);
  [585, 690, 795, 900].forEach((x, i) => knob(x, 100, 'KNOB' + (i + 1), 89 + i, 97 + i));

  // OCT−/OCT+ stay rectangles (as on the unit); the name is inside like the 12 buttons.
  [['OCT−', 39], ['OCT+', 40]].forEach(([label, note], i) =>
    controls.push({ id: 'btn.' + label, kind: 'button', label, x: [88, 180][i] - 34, y: 288, w: 68, h: 38, r: 8, note }));

  // The 12 buttons: 8.2 mm squares.
  const pitch = 10.2 * S, size = Math.round(8.2 * S);

  // 6 x 2 square buttons in their tray, under KNOB1-4.
  const trayW = Math.round(64.7 * S), trayH = Math.round(21.7 * S);
  const trayX = Math.round(742 - trayW / 2), trayY = 172;
  shapes.push({ type: 'rect', x: trayX, y: trayY, w: trayW, h: trayH, r: 16, style: 'group' });
  const bx = trayX + (trayW - (5 * pitch + size)) / 2, by = trayY + (trayH - (pitch + size)) / 2;
  const BUTTONS = ['FX', 'SEL', 'ENV', 'LFO', 'EDIT', 'GLO', 'HOME', 'SAVE', 'ARP', 'SEQ', 'PLAY/STOP', 'REC'];
  BUTTONS.forEach((label, k) => {
    const col = k % 6, row = Math.floor(k / 6);
    const c = { id: 'btn.' + label, kind: 'button', label, x: Math.round(bx + col * pitch), y: Math.round(by + row * pitch), w: size, h: size, r: 8, note: 41 + k };
    if (label === 'PLAY/STOP') c.caption = 'PLAY\n/\nSTOP'; // three lines inside the square
    controls.push(c);
  });

  // 27 keys (F3 = 53 to G5 = 79): 16 white keys across the lower part of the body.
  const kbX = 40, kbY = 352, kbW = bodyW - 2 * (kbX - M), kbH = 236;
  shapes.push({ type: 'rect', x: kbX, y: kbY, w: kbW, h: kbH, r: 18, style: 'group' });
  const NAMES = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];
  const keyName = n => NAMES[n % 12] + (Math.floor(n / 12) - 1);
  const kw = (kbW - 16) / 16, x0 = kbX + 8, wx = {};
  let i = 0;
  for (let n = 53; n < 80; n++) {
    if (![0, 2, 4, 5, 7, 9, 11].includes(n % 12)) continue;
    const xw = x0 + i++ * kw; wx[n] = xw;
    controls.push({ id: 'key.' + n, kind: 'key', label: keyName(n), x: Math.round(xw + 5), y: kbY + 120, w: Math.round(kw - 10), h: 104, r: 20, note: n });
  }
  for (let n = 53; n < 80; n++) {
    if (![1, 3, 6, 8, 10].includes(n % 12)) continue;
    const xb = wx[n - 1] + kw / 2;
    controls.push({ id: 'key.' + n, kind: 'key', label: keyName(n), x: Math.round(xb + 9), y: kbY + 12, w: Math.round(kw - 18), h: 98, r: 18, note: n });
  }
  return {
    format: 'padkey-layout', version: 1,
    id: 'fm1', name: 'FM-1', maker: 'M-VAVE',
    note: 'Needs the FM-1 Macropad Patch firmware (github.com/smememe/fm1-macropad-patch).',
    match: { port: 'FM-1', channel: 1 },
    width: bodyW + 2 * M, height: bodyH + 2 * M, shapes, controls,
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
    // Pad 1 bottom-left, left to right, bottom row first (checked on the unit, 2026-11-22).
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
    // macOS names the pad port "…Pocket-Master"; Windows names it plain "SMC-PAD Pocket" next to
    // "MIDIIN2 (SMC-PAD Pocket)" / "MIDIIN3 (…)", which must not match (本人 12-04, Windows 11).
    match: { port: 'SMC-PAD Pocket-Master', portExact: ['SMC-PAD Pocket'], channel: 10 },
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
