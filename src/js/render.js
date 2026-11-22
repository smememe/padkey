// Draws a layout as SVG. Every control gets data-control (its id); knob arrows get data-dir.
// Like the Stream Deck app, what a control does is written on the control itself, because the
// FM-1 has too many keys for a list to be readable.

const NS = 'http://www.w3.org/2000/svg';

function el(name, attrs, text) {
  const e = document.createElementNS(NS, name);
  for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, String(v));
  if (text != null) e.textContent = text;
  return e;
}

function label(x, y, text, cls) {
  return el('text', { x, y, class: cls, 'text-anchor': 'middle', 'dominant-baseline': 'central' }, text);
}

/** Rough text width: CJK and symbols are about one em, Latin about 0.6 em. */
export function textWidth(s, size) {
  let w = 0;
  for (const ch of s) w += /[\u0000-ɏ]/.test(ch) ? 0.6 : 1;
  return w * size;
}

/** Shrinks the font down to minSize, then cuts the text with an ellipsis, to fit maxWidth. */
export function fit(s, maxWidth, size, minSize = 9) {
  let z = size;
  while (z > minSize && textWidth(s, z) > maxWidth) z -= 1;
  if (textWidth(s, z) <= maxWidth) return { text: s, size: z };
  let t = s;
  while (t.length > 1 && textWidth(t + '…', z) > maxWidth) t = t.slice(0, -1);
  return { text: t + '…', size: z };
}

function fitted(x, y, s, maxWidth, size, cls, minSize = 9) {
  const f = fit(s, maxWidth, size, minSize);
  const t = label(x, y, f.text, cls);
  t.setAttribute('font-size', f.size);
  if (f.text !== s) t.append(el('title', {}, s));
  return t;
}

/**
 * @param {object} layout
 * @param {(key: string) => (string|null)} assigned  text to show for a control id, or
 *   `${id}:cw` / `${id}:ccw` for knob directions; null when nothing is assigned.
 */
export function renderLayout(layout, assigned) {
  const svg = el('svg', { viewBox: `0 0 ${layout.width} ${layout.height}`, class: 'layout ' + layout.id, role: 'img', 'aria-label': layout.name });
  for (const s of layout.shapes) {
    if (s.type === 'rect') svg.append(el('rect', { x: s.x, y: s.y, width: s.w, height: s.h, rx: s.r ?? 0, class: 'shape ' + s.style }));
    if (s.type === 'text') svg.append(label(s.x, s.y, s.text, 'shape-text'));
  }
  for (const c of layout.controls) {
    const g = el('g', { class: `control ${c.kind}${c.inactive ? ' inactive' : ''}`, 'data-control': c.id });
    if (c.kind === 'knob') {
      g.append(el('circle', { cx: c.x, cy: c.y, r: c.r, class: 'face' }));
      g.append(el('line', { x1: c.x, y1: c.y - 6, x2: c.x, y2: c.y - c.r + 2, class: 'pointer' }));
      g.append(label(c.x, c.y - c.r - 13, c.label, 'name'));
      if (c.inactive) {
        g.append(label(c.x, c.y + c.r + 13, 'MIDIなし', 'name dim'));
      } else {
        g.append(el('path', { d: `M${c.x + c.r + 5} ${c.y - 8} l9 8 l-9 8 z`, class: 'arrow', 'data-dir': 'cw' }));
        g.append(el('path', { d: `M${c.x - c.r - 5} ${c.y - 8} l-9 8 l9 8 z`, class: 'arrow', 'data-dir': 'ccw' }));
        const cw = assigned(c.id + ':cw'), ccw = assigned(c.id + ':ccw');
        if (cw || ccw) g.classList.add('assigned');
        g.append(fitted(c.x, c.y + c.r + 13, '↻ ' + (cw ?? '—'), 92, 11, 'assign' + (cw ? '' : ' empty')));
        g.append(fitted(c.x, c.y + c.r + 28, '↺ ' + (ccw ?? '—'), 92, 11, 'assign' + (ccw ? '' : ' empty')));
      }
    } else {
      g.append(el('rect', { x: c.x, y: c.y, width: c.w, height: c.h, rx: c.r ?? 0, class: 'face' }));
      const text = assigned(c.id);
      const cx = c.x + c.w / 2;
      if (text) g.classList.add('assigned');
      {
        // Buttons, keys and pads. Unassigned: the printed name (FX, PLAY / STOP, F3, Pad 1…)
        // small at the bottom. Assigned: only the assignment, centred, with the name hidden
        // (the macropad firmware ignores the printed functions anyway).
        const big = c.kind === 'pad';
        if (text) {
          const size = big ? 18 : 12, maxW = c.w - 6;
          const one = fit(text, maxW, size);
          const chars = [...text];
          if (one.text === text || chars.length < 2 || c.h < 30) {
            g.append(fitted(cx, c.y + c.h / 2, text, maxW, size, 'assign'));
          } else {
            // Too long for one line: break it in the middle and use two lines.
            const half = Math.ceil(chars.length / 2);
            const [a, b] = [chars.slice(0, half).join(''), chars.slice(half).join('')];
            const lh = big ? 20 : 13;
            const ta = fitted(cx, c.y + c.h / 2 - lh / 2, a, maxW, size - 1, 'assign');
            const tb = fitted(cx, c.y + c.h / 2 + lh / 2, b, maxW, size - 1, 'assign');
            ta.append(el('title', {}, text));
            g.append(ta, tb);
          }
        } else {
          const lines = (c.caption ?? c.label).split('\n');
          const lineH = lines.length > 2 ? 9 : 11;
          const bottom = c.y + c.h - (big ? 14 : 10);
          lines.forEach((line, n) => {
            g.append(fitted(cx, bottom - (lines.length - 1 - n) * lineH, line, c.w - 4, big ? 11 : 10, 'caption', 7));
          });
        }
      }
    }
    svg.append(g);
  }
  return svg;
}
