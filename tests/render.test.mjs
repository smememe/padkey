// node --test tests/render.test.mjs
import { describe, test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { fit, iconNode, renderLayout, textWidth } from '../src/js/render.js';

class FakeElement {
  constructor(ns, tag) {
    this.ns = ns;
    this.tag = tag;
    this.attrs = new Map();
    this.children = [];
    this.textContent = '';
    this.innerHTML = '';
    this.classList = {
      add: (...names) => {
        const cur = new Set((this.attrs.get('class') ?? '').split(/\s+/).filter(Boolean));
        for (const n of names) {
          if (n) cur.add(n);
        }
        this.attrs.set('class', [...cur].join(' '));
      },
    };
  }
  setAttribute(k, v) { this.attrs.set(k, String(v)); }
  getAttribute(k) { return this.attrs.has(k) ? this.attrs.get(k) : null; }
  append(...nodes) { this.children.push(...nodes); }
  prepend(...nodes) { this.children.unshift(...nodes); }
}

const fakeDocument = {
  createElementNS(ns, tag) {
    return new FakeElement(ns, tag);
  },
};

function hasClass(el, name) {
  return (el.getAttribute('class') ?? '').split(/\s+/).includes(name);
}

function makeLayout(controls) {
  return { id: 'test', name: 'Test', width: 400, height: 300, shapes: [], controls };
}

function findControl(svg, id) {
  const g = svg.children.find(c => c.tag === 'g' && c.getAttribute('data-control') === id);
  assert.ok(g, `control group ${id} should exist`);
  return g;
}

function findIcon(g) {
  return g.children.find(c => c.tag === 'svg' && hasClass(c, 'assign-icon')) ?? null;
}

function findAssignTexts(g) {
  return g.children.filter(c => c.tag === 'text' && hasClass(c, 'assign'));
}

function num(el, attr) {
  return Number(el.getAttribute(attr));
}

function assertClose(actual, expected, eps = 1e-6, message = '') {
  assert.ok(
    Math.abs(actual - expected) <= eps,
    `${message ? message + ': ' : ''}expected ${actual} to be within ${eps} of ${expected}`,
  );
}

describe('render.js icon and label layout', () => {
  let hadDocument = false;
  let prevDocument;

  before(() => {
    hadDocument = Object.hasOwn(globalThis, 'document');
    prevDocument = globalThis.document;
    globalThis.document = fakeDocument;
  });

  after(() => {
    if (hadDocument) {
      globalThis.document = prevDocument;
    } else {
      delete globalThis.document;
    }
  });

  test('icon and text form a vertically centred block with ~2px gap, even on a tall key', () => {
    const controls = [
      { id: 'pad.1', kind: 'pad', label: 'Pad 1', x: 64, y: 100, w: 97, h: 97, r: 4 },
      { id: 'btn.1', kind: 'button', label: 'FX', x: 200, y: 100, w: 49, h: 49, r: 8 },
      { id: 'key.1', kind: 'key', label: 'C4', x: 280, y: 100, w: 47, h: 104, r: 20 },
      { id: 'key.2', kind: 'key', label: 'D4', x: 340, y: 100, w: 47, h: 104, r: 20 },
    ];
    const svg = renderLayout(makeLayout(controls), id => {
      if (id === 'key.2') return { tap: null, icon: 'pen' };
      return { tap: 'ペン', icon: 'pen' };
    });

    for (const c of controls.slice(0, 3)) {
      const g = findControl(svg, c.id);
      const ic = findIcon(g);
      const texts = findAssignTexts(g);
      assert.ok(ic, `${c.id} should render an icon`);
      assert.equal(texts.length, 1, `${c.id} should render 1 line of text`);

      const iconTop = num(ic, 'y');
      const iconH = num(ic, 'height');
      const iconBottom = iconTop + iconH;
      const fontSize = num(texts[0], 'font-size');
      const textY = num(texts[0], 'y');
      const textTop = textY - fontSize * 0.6;
      const textBottom = textY + fontSize * 0.6;

      assertClose(textTop - iconBottom, 2, 1e-6, `${c.id} gap between icon and text`);
      assertClose((iconTop + textBottom) / 2, c.y + c.h / 2, 1e-6, `${c.id} block vertical centre`);
    }

    // Icon without text is centred vertically in the control.
    const keyOnly = controls[3];
    const gOnly = findControl(svg, keyOnly.id);
    const icOnly = findIcon(gOnly);
    assert.ok(icOnly);
    assert.equal(findAssignTexts(gOnly).length, 0);
    assertClose(num(icOnly, 'y') + num(icOnly, 'height') / 2, keyOnly.y + keyOnly.h / 2, 1e-6);
  });

  test('text size matches icon-less controls (18 on pad, 12 on small) and fit shrinks or truncates when narrow', () => {
    const controls = [
      { id: 'pad.icon', kind: 'pad', label: 'Pad 1', x: 20, y: 20, w: 97, h: 97 },
      { id: 'pad.plain', kind: 'pad', label: 'Pad 2', x: 130, y: 20, w: 97, h: 97 },
      { id: 'btn.icon', kind: 'button', label: 'B1', x: 240, y: 20, w: 49, h: 49 },
      { id: 'btn.plain', kind: 'button', label: 'B2', x: 300, y: 20, w: 49, h: 49 },
      { id: 'btn.narrow', kind: 'button', label: 'B3', x: 240, y: 90, w: 49, h: 49 },
    ];
    const svg = renderLayout(makeLayout(controls), id => {
      if (id === 'pad.icon') return { tap: '保存', icon: 'save' };
      if (id === 'pad.plain') return { tap: '保存' };
      if (id === 'btn.icon') return { tap: '保存', icon: 'save' };
      if (id === 'btn.plain') return { tap: '保存' };
      if (id === 'btn.narrow') return { tap: 'コピー済', icon: 'copy' };
      return null;
    });

    assert.equal(num(findAssignTexts(findControl(svg, 'pad.icon'))[0], 'font-size'), 18);
    assert.equal(num(findAssignTexts(findControl(svg, 'pad.plain'))[0], 'font-size'), 18);
    assert.equal(num(findAssignTexts(findControl(svg, 'btn.icon'))[0], 'font-size'), 12);
    assert.equal(num(findAssignTexts(findControl(svg, 'btn.plain'))[0], 'font-size'), 12);

    // fit() unit checks: unchanged when fitting, shrinks to minSize, then truncates with ellipsis.
    assert.deepEqual(fit('保存', 43, 12), { text: '保存', size: 12 });
    const shrunk = fit('左右反転', 43, 12, 9);
    assert.equal(shrunk.text, '左右反転');
    assert.equal(shrunk.size, 10);
    assert.ok(textWidth(shrunk.text, shrunk.size) <= 43);

    const cut = fit('とても長いラベル文字列', 43, 12, 9);
    assert.equal(cut.size, 9);
    assert.ok(cut.text.endsWith('…'));
    assert.ok(textWidth(cut.text, cut.size) <= 43);

    // Narrow 1-line label that fits after shrinking stays 1 line with smaller font-size.
    const narrowTexts = findAssignTexts(findControl(svg, 'btn.narrow'));
    assert.equal(narrowTexts.length, 1);
    assert.equal(narrowTexts[0].textContent, 'コピー済');
    assert.ok(num(narrowTexts[0], 'font-size') < 12);
  });

  test('label that cannot fit on one line wraps into two lines with lowered font size', () => {
    const controls = [
      { id: 'pad.wrap', kind: 'pad', label: 'Pad 1', x: 20, y: 20, w: 97, h: 97 },
      { id: 'btn.wrap', kind: 'button', label: 'B1', x: 140, y: 20, w: 49, h: 49 },
      { id: 'key.wrap', kind: 'key', label: 'C4', x: 210, y: 20, w: 47, h: 104 },
    ];
    const padLabel = '新しいラスターレイヤーを作成';
    const smallLabel = '左右に回転する';
    const svg = renderLayout(makeLayout(controls), id => {
      if (id === 'pad.wrap') return { tap: padLabel, icon: 'layers' };
      return { tap: smallLabel, icon: 'rotate-cw' };
    });

    // Pad (big): textSize 18 -> lineSize 17 (or smaller if fit shrinks a line), lh = 20.
    const padG = findControl(svg, 'pad.wrap');
    const padTexts = findAssignTexts(padG);
    assert.equal(padTexts.length, 2);
    assert.ok(num(padTexts[0], 'font-size') <= 17);
    assert.ok(num(padTexts[1], 'font-size') <= 17);
    assertClose(num(padTexts[1], 'y') - num(padTexts[0], 'y'), 20);
    assert.ok(padTexts[0].children.some(ch => ch.tag === 'title' && ch.textContent === padLabel));

    // Small button and tall key: textSize 12 -> lineSize <= 11, lh = 13.
    for (const c of controls.slice(1)) {
      const g = findControl(svg, c.id);
      const ic = findIcon(g);
      const texts = findAssignTexts(g);
      assert.ok(ic);
      assert.equal(texts.length, 2);
      assert.ok(num(texts[0], 'font-size') <= 11);
      assert.ok(num(texts[1], 'font-size') <= 11);
      assertClose(num(texts[1], 'y') - num(texts[0], 'y'), 13);
      assert.ok(texts[0].children.some(ch => ch.tag === 'title' && ch.textContent === smallLabel));

      // Icon and 2-line text block stays vertically centred with a 2px gap above line 1.
      const iconTop = num(ic, 'y');
      const iconBottom = iconTop + num(ic, 'height');
      const lineSize = 11;
      const line1Top = num(texts[0], 'y') - lineSize * 0.6;
      const line2Bottom = num(texts[1], 'y') + lineSize * 0.6;
      assertClose(line1Top - iconBottom, 2, 1e-6, `${c.id} 2-line gap`);
      assertClose((iconTop + line2Bottom) / 2, c.y + c.h / 2, 1e-6, `${c.id} 2-line vertical centre`);
    }
  });

  test('icon stays inside normal controls and clamps to minimum size 6 on tiny controls', () => {
    const normalControls = [
      { id: 'pad.1', kind: 'pad', label: 'Pad 1', x: 20, y: 20, w: 97, h: 97 },
      { id: 'btn.1', kind: 'button', label: 'B1', x: 140, y: 20, w: 49, h: 49 },
      { id: 'btn.2line', kind: 'button', label: 'B2', x: 200, y: 20, w: 49, h: 49 },
      { id: 'key.1', kind: 'key', label: 'C4', x: 260, y: 20, w: 47, h: 104 },
    ];
    const svgNormal = renderLayout(makeLayout(normalControls), id => {
      if (id === 'btn.2line') return { tap: '左右に回転する', icon: 'rotate-cw' };
      return { tap: 'ペン', icon: 'pen' };
    });

    for (const c of normalControls) {
      const ic = findIcon(findControl(svgNormal, c.id));
      assert.ok(ic, `${c.id} should have an icon`);
      const x = num(ic, 'x');
      const y = num(ic, 'y');
      const w = num(ic, 'width');
      const h = num(ic, 'height');
      assert.equal(w, h);
      assert.ok(w >= 6, `${c.id} iconSize >= 6`);
      assert.ok(x >= c.x && x + w <= c.x + c.w, `${c.id} icon horizontally within control`);
      assert.ok(y >= c.y && y + h <= c.y + c.h, `${c.id} icon vertically within control`);
    }

    // Tiny controls: iconSize clamps at 6 (both via narrow width and via negative iconRoom).
    const tinyControls = [
      { id: 'tiny.narrow', kind: 'button', label: 'N', x: 10, y: 10, w: 16, h: 40 },
      { id: 'tiny.short', kind: 'button', label: 'S', x: 40, y: 10, w: 49, h: 24 },
    ];
    const svgTiny = renderLayout(makeLayout(tinyControls), id => {
      if (id === 'tiny.narrow') return { tap: null, icon: 'pen' };
      return { tap: '左右に回転する', icon: 'pen' };
    });

    for (const c of tinyControls) {
      const ic = findIcon(findControl(svgTiny, c.id));
      assert.ok(ic, `${c.id} should still render an icon`);
      assert.equal(num(ic, 'width'), 6, `${c.id} icon width clamped to 6`);
      assert.equal(num(ic, 'height'), 6, `${c.id} icon height clamped to 6`);
    }
  });

  test('unknown icon name falls back to text-only rendering without an icon node', () => {
    assert.equal(iconNode('no-such-icon', 20, 20, 12), null);
    assert.equal(iconNode('toString', 20, 20, 12), null);
    assert.equal(iconNode('', 20, 20, 12), null);

    const controls = [
      { id: 'btn.unknown', kind: 'button', label: 'B1', x: 20, y: 20, w: 49, h: 49 },
      { id: 'btn.proto', kind: 'button', label: 'B2', x: 80, y: 20, w: 49, h: 49 },
    ];
    const svg = renderLayout(makeLayout(controls), id => {
      if (id === 'btn.unknown') return { tap: '保存', icon: 'no-such-icon' };
      return { tap: '保存', icon: 'toString' };
    });

    for (const c of controls) {
      const g = findControl(svg, c.id);
      assert.equal(findIcon(g), null, `${c.id} should not render an icon`);
      const texts = findAssignTexts(g);
      assert.equal(texts.length, 1);
      assert.equal(texts[0].textContent, '保存');
      assert.equal(num(texts[0], 'font-size'), 12);
      assertClose(num(texts[0], 'y'), c.y + c.h / 2, 1e-6, `${c.id} text centred vertically`);
    }
  });

  test('long-press control shows both icon and tap title in the upper half', () => {
    const controls = [
      { id: 'pad.1', kind: 'pad', label: 'Pad 1', x: 20, y: 20, w: 97, h: 97 },
      { id: 'btn.1', kind: 'button', label: 'B1', x: 140, y: 20, w: 49, h: 49 },
      { id: 'key.1', kind: 'key', label: 'C4', x: 210, y: 20, w: 47, h: 104 },
    ];
    const svg = renderLayout(makeLayout(controls), () => ({ tap: 'ペン', long: '鉛筆', icon: 'pen' }));

    for (const c of controls) {
      const g = findControl(svg, c.id);
      const ic = findIcon(g);
      const [name, long] = findAssignTexts(g);
      assert.ok(ic, `${c.id} should render an icon`);
      assert.equal(name.textContent, 'ペン');
      assert.equal(long.textContent, '鉛筆');
      const half = num(name, 'font-size') * 0.6;
      assert.ok(num(ic, 'y') >= c.y, `${c.id} icon inside the top edge`);
      assert.ok(num(ic, 'y') + num(ic, 'height') <= num(name, 'y') - half, `${c.id} icon above title`);
      assert.ok(num(name, 'y') + half <= c.y + c.h / 2, `${c.id} title stays in the upper half`);
    }
  });

  test('a title without a tap action is shown but marked as having no action', () => {
    const controls = [
      { id: 'key.1', kind: 'key', label: 'C4', x: 20, y: 20, w: 47, h: 104 },
      { id: 'key.2', kind: 'key', label: 'D4', x: 80, y: 20, w: 47, h: 104 },
    ];
    const svg = renderLayout(makeLayout(controls), id => (id === 'key.1'
      ? { tap: 'スパッタリング', long: 'きわふわ', icon: 'pen', tapNoAction: true }
      : { tap: 'カケアミ', icon: 'pen', tapNoAction: true }));
    for (const c of controls) {
      const g = findControl(svg, c.id);
      assert.ok(hasClass(g, 'tap-no-action'), `${c.id} marked`);
      assert.ok(findIcon(g), `${c.id} icon`);
      assert.ok(findAssignTexts(g).length >= 1, `${c.id} title shown`);
    }
  });

  test('long-press icon stacks vertically on pads and keys and sits side-by-side on small buttons without overflow', () => {
    const controls = [
      { id: 'pad.1', kind: 'pad', label: 'Pad 1', x: 20, y: 20, w: 97, h: 97 },
      { id: 'key.1', kind: 'key', label: 'C4', x: 140, y: 20, w: 47, h: 104 },
      { id: 'btn.1', kind: 'button', label: 'B1', x: 210, y: 20, w: 49, h: 49 },
    ];
    const svg = renderLayout(makeLayout(controls), id => {
      if (id === 'btn.1') return { tap: '保存', icon: 'save', long: '別名で保存', longIcon: 'copy' };
      return { tap: 'ペン', icon: 'pen', long: '鉛筆', longIcon: 'pencil' };
    });

    // Pad and tall key: lower half stacks icon above title vertically, inside lower half.
    for (const c of controls.slice(0, 2)) {
      const g = findControl(svg, c.id);
      const icons = g.children.filter(ch => ch.tag === 'svg' && hasClass(ch, 'assign-icon'));
      const longIc = icons.find(ch => hasClass(ch, 'long'));
      const longText = findAssignTexts(g).find(t => hasClass(t, 'long'));
      assert.ok(longIc, `${c.id} should render a long-press icon`);
      assert.ok(longText, `${c.id} should render a long-press title`);

      const midY = c.y + c.h / 2;
      const icY = num(longIc, 'y');
      const icH = num(longIc, 'height');
      const icX = num(longIc, 'x');
      const icW = num(longIc, 'width');
      const halfText = num(longText, 'font-size') * 0.6;
      const textY = num(longText, 'y');

      assert.ok(icX >= c.x && icX + icW <= c.x + c.w, `${c.id} long icon horizontally within control`);
      assert.ok(icY >= midY, `${c.id} long icon starts in lower half`);
      assert.ok(icY + icH <= textY - halfText, `${c.id} long icon stacked above title`);
      assert.ok(textY + halfText <= c.y + c.h, `${c.id} long title stays inside bottom edge`);
    }

    // Small button: lower half places icon to the left of truncated title on the same row.
    const btn = controls[2];
    const btnG = findControl(svg, btn.id);
    const btnLongIc = btnG.children.find(ch => ch.tag === 'svg' && hasClass(ch, 'assign-icon') && hasClass(ch, 'long'));
    const btnLongText = findAssignTexts(btnG).find(t => hasClass(t, 'long'));
    assert.ok(btnLongIc, 'btn.1 should render a long-press icon');
    assert.ok(btnLongText, 'btn.1 should render a long-press title');

    const midY = btn.y + btn.h / 2;
    const icX = num(btnLongIc, 'x');
    const icY = num(btnLongIc, 'y');
    const icW = num(btnLongIc, 'width');
    const icH = num(btnLongIc, 'height');
    const textX = num(btnLongText, 'x');
    const textY = num(btnLongText, 'y');
    const halfText = num(btnLongText, 'font-size') * 0.6;
    const textW = textWidth(btnLongText.textContent, num(btnLongText, 'font-size'));

    assertClose(icY + icH / 2, textY, 1e-6, 'btn.1 long icon and title share vertical centre');
    assert.ok(icX + icW < textX - textW / 2 + 1e-6, 'btn.1 long icon sits to the left of title');
    assert.ok(icX >= btn.x && textX + textW / 2 <= btn.x + btn.w, 'btn.1 side-by-side block stays within horizontal bounds');
    assert.ok(icY >= midY && icY + icH <= btn.y + btn.h, 'btn.1 long icon stays inside lower half');
    assert.ok(textY - halfText >= midY && textY + halfText <= btn.y + btn.h, 'btn.1 long title stays inside lower half');
    assert.ok(btnLongText.textContent.endsWith('…'), 'btn.1 long title truncates with ellipsis');
    assert.ok(btnLongText.children.some(ch => ch.tag === 'title' && ch.textContent === '別名で保存'), 'btn.1 full long title kept in <title>');
  });

  test('long-press icon handles icon-only, unknown name fallback, and longNoAction class', () => {
    const controls = [
      { id: 'btn.iconOnly', kind: 'button', label: 'B1', x: 20, y: 20, w: 49, h: 49 },
      { id: 'btn.unknown', kind: 'button', label: 'B2', x: 80, y: 20, w: 49, h: 49 },
    ];
    const svg = renderLayout(makeLayout(controls), id => (id === 'btn.iconOnly'
      ? { tap: 'ペン', long: null, longIcon: 'eraser', longNoAction: true }
      : { tap: 'ペン', long: '鉛筆', longIcon: 'no-such-icon' }));

    const gOnly = findControl(svg, 'btn.iconOnly');
    assert.ok(hasClass(gOnly, 'has-long'));
    assert.ok(hasClass(gOnly, 'long-no-action'));
    const icOnly = gOnly.children.find(ch => ch.tag === 'svg' && hasClass(ch, 'assign-icon') && hasClass(ch, 'long'));
    assert.ok(icOnly);
    assert.equal(findAssignTexts(gOnly).filter(t => hasClass(t, 'long')).length, 0);

    const gUnk = findControl(svg, 'btn.unknown');
    assert.equal(gUnk.children.filter(ch => ch.tag === 'svg' && hasClass(ch, 'long')).length, 0);
    const unkText = findAssignTexts(gUnk).find(t => hasClass(t, 'long'));
    assert.ok(unkText);
    assert.equal(unkText.textContent, '鉛筆');

    // Unknown longIcon alone (with no long label) must not split the control into has-long.
    const svgOnlyUnk = renderLayout(makeLayout([
      { id: 'btn.unkOnly', kind: 'button', label: 'B3', x: 20, y: 20, w: 49, h: 49 },
    ]), () => ({ tap: 'ペン', long: null, longIcon: 'no-such-icon' }));
    const gUnkOnly = findControl(svgOnlyUnk, 'btn.unkOnly');
    assert.ok(!hasClass(gUnkOnly, 'has-long'));
    assert.equal(gUnkOnly.children.filter(ch => hasClass(ch, 'split-line')).length, 0);
  });
});
