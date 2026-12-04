// Draws a layout as SVG. Every control gets data-control (its id); knob arrows get data-dir.
// Like the Stream Deck app, what a control does is written on the control itself, because the
// FM-1 has too many keys for a list to be readable.

import { ICONS } from './icon-data.js';

const NS = 'http://www.w3.org/2000/svg';
/** Lucide draws at 2; a little heavier reads better on the small controls. */
export const ICON_STROKE = 2.5;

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

/** A Lucide icon (by name) drawn in a size×size box centred on (cx, cy); null for an unknown name. */
export function iconNode(name, cx, cy, size) {
  const body = name && Object.hasOwn(ICONS, name) ? ICONS[name] : null;
  if (!body) return null;
  const s = el('svg', { x: cx - size / 2, y: cy - size / 2, width: size, height: size, viewBox: '0 0 24 24', class: 'assign-icon', fill: 'none', stroke: 'currentColor', 'stroke-width': ICON_STROKE, 'stroke-linecap': 'round', 'stroke-linejoin': 'round' });
  s.innerHTML = body;
  return s;
}

/**
 * @param {object} layout
 * @param {(key: string) => (string|{tap?: string|null, long?: string|null, inherited?: boolean}|null)} assigned
 *   text (or {tap, long, inherited} when a long press is assigned or inherited from the common profile)
 *   to show for a control id, or `${id}:cw` / `${id}:ccw` for knob directions; null when nothing is assigned.
 */
export function renderLayout(layout, assigned) {
  // Trim most of the empty margin around the body so the unit is drawn as large as the stage allows.
  const m = 14;
  const svg = el('svg', { viewBox: `${m} ${m} ${layout.width - 2 * m} ${layout.height - 2 * m}`, class: 'layout ' + layout.id, role: 'img', 'aria-label': layout.name });
  let defs = null;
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
        const rawCw = assigned(c.id + ':cw'), rawCcw = assigned(c.id + ':ccw');
        const cw = typeof rawCw === 'object' && rawCw ? rawCw.tap : rawCw;
        const ccw = typeof rawCcw === 'object' && rawCcw ? rawCcw.tap : rawCcw;
        const cwInh = !!(typeof rawCw === 'object' && rawCw?.inherited);
        const ccwInh = !!(typeof rawCcw === 'object' && rawCcw?.inherited);
        const cwNo = !!(typeof rawCw === 'object' && rawCw?.tapNoAction);
        const ccwNo = !!(typeof rawCcw === 'object' && rawCcw?.tapNoAction);
        if (cw || ccw) {
          g.classList.add('assigned');
          if ((!cw || cwInh) && (!ccw || ccwInh)) g.classList.add('inherited');
        }
        g.append(fitted(c.x, c.y + c.r + 13, '↻ ' + (cw ?? '—'), 92, 11, 'assign' + (cw ? (cwInh ? ' inherited-text' : '') + (cwNo ? ' no-action' : '') : ' empty')));
        g.append(fitted(c.x, c.y + c.r + 28, '↺ ' + (ccw ?? '—'), 92, 11, 'assign' + (ccw ? (ccwInh ? ' inherited-text' : '') + (ccwNo ? ' no-action' : '') : ' empty')));
      }
    } else {
      const raw = assigned(c.id);
      const tap = typeof raw === 'string' ? raw : (raw?.tap ?? null);
      const long = typeof raw === 'object' && raw ? (raw.long ?? null) : null;
      const inherited = !!(typeof raw === 'object' && raw?.inherited);
      const icon = typeof raw === 'object' && raw ? (raw.icon ?? null) : null;
      const longIcon = typeof raw === 'object' && raw ? (raw.longIcon ?? null) : null;
      if (inherited) g.classList.add('inherited');
      // Title or icon set but no action yet: drawn greyed out.
      if (typeof raw === 'object' && raw?.tapNoAction) g.classList.add('tap-no-action');
      if (typeof raw === 'object' && raw?.longNoAction) g.classList.add('long-no-action');
      const cx = c.x + c.w / 2;
      const big = c.kind === 'pad';
      const hasValidLongIcon = Boolean(longIcon && Object.hasOwn(ICONS, longIcon));
      const hasLong = Boolean(long || hasValidLongIcon);

      if (hasLong) {
        g.classList.add('assigned', 'has-long');
        if (!tap && !icon) g.classList.add('tap-empty');

        if (!defs) {
          defs = el('defs', {});
          svg.prepend(defs);
        }
        const clipId = `clip-${layout.id}-${c.id.replace(/[^a-zA-Z0-9_-]/g, '_')}`;
        const clip = el('clipPath', { id: clipId });
        clip.append(el('rect', { x: c.x, y: c.y, width: c.w, height: c.h, rx: c.r ?? 0 }));
        defs.append(clip);

        const midY = c.y + c.h / 2;
        const halfH = c.h / 2;
        g.append(el('rect', { x: c.x, y: c.y, width: c.w, height: c.h, rx: c.r ?? 0, class: 'face' }));
        g.append(el('rect', {
          x: c.x,
          y: midY,
          width: c.w,
          height: halfH,
          class: 'face-long',
          'clip-path': `url(#${clipId})`,
        }));
        g.append(el('line', {
          x1: c.x,
          y1: midY,
          x2: c.x + c.w,
          y2: midY,
          class: 'split-line',
          'clip-path': `url(#${clipId})`,
        }));
        g.append(el('rect', { x: c.x, y: c.y, width: c.w, height: c.h, rx: c.r ?? 0, class: 'face-border' }));

        const isKey = c.kind === 'key';
        const maxW = c.w - (isKey ? 10 : 6);
        const tapY = c.y + c.h * (isKey ? 0.30 : 0.26);
        const longY = c.y + c.h * (isKey ? 0.70 : 0.74);
        const tapSize = big ? 16 : 11;
        const longSize = big ? 14 : 10;

        const iconSize = Math.min(c.h * 0.23, big ? 17 : 11);
        // With both an icon and a title, stack them as one block centred in the upper half.
        const nameSize = big ? 13 : 9;
        const gap = 1;
        const blockTop = c.y + (halfH - (iconSize + gap + nameSize * 1.2)) / 2;
        const tapIcon = iconNode(icon, cx, tap ? blockTop + iconSize / 2 : tapY, iconSize);
        if (tapIcon) {
          g.append(tapIcon);
          if (tap) g.append(fitted(cx, blockTop + iconSize + gap + nameSize * 0.6, tap, maxW, nameSize, 'assign', 7));
        } else if (tap) {
          g.append(fitted(cx, tapY, tap, maxW, tapSize, 'assign', 8));
        }

        // Lower half (long press): stack vertically when halfH >= 36 (pads and tall keys);
        // place icon and truncated title side-by-side on shorter buttons so nothing overflows.
        if (hasValidLongIcon) {
          if (halfH >= 36) {
            const lIconSize = Math.max(6, Math.min(c.h * 0.23, big ? 17 : 11));
            const lNameSize = big ? 13 : 9;
            const lGap = 1;
            const lBlockTop = midY + (halfH - (lIconSize + lGap + lNameSize * 1.2)) / 2;
            const lIcon = iconNode(longIcon, cx, long ? lBlockTop + lIconSize / 2 : longY, lIconSize);
            if (lIcon) {
              lIcon.classList.add('long');
              g.append(lIcon);
            }
            if (long) {
              g.append(fitted(cx, lBlockTop + lIconSize + lGap + lNameSize * 0.6, long, maxW, lNameSize, 'assign long', 7));
            }
          } else if (long) {
            const lIconSize = Math.max(6, Math.min(halfH * 0.5, 10));
            const lGap = 2;
            const availW = Math.max(8, maxW - lIconSize - lGap);
            const f = fit(long, availW, 9, 7);
            const tw = Math.min(availW, textWidth(f.text, f.size));
            const totalW = lIconSize + lGap + tw;
            const startX = cx - totalW / 2;
            const lIcon = iconNode(longIcon, startX + lIconSize / 2, longY, lIconSize);
            if (lIcon) {
              lIcon.classList.add('long');
              g.append(lIcon);
            }
            const t = label(startX + lIconSize + lGap + tw / 2, longY, f.text, 'assign long');
            t.setAttribute('font-size', f.size);
            if (f.text !== long) t.append(el('title', {}, long));
            g.append(t);
          } else {
            const lIconSize = Math.max(6, Math.min(halfH * 0.5, 10));
            const lIcon = iconNode(longIcon, cx, longY, lIconSize);
            if (lIcon) {
              lIcon.classList.add('long');
              g.append(lIcon);
            }
          }
        } else if (long) {
          g.append(fitted(cx, longY, long, maxW, longSize, 'assign long', 7));
        }
      } else {
        g.append(el('rect', { x: c.x, y: c.y, width: c.w, height: c.h, rx: c.r ?? 0, class: 'face' }));
        if (tap || icon) g.classList.add('assigned');
        // Buttons, keys and pads. Unassigned: the printed name (FX, PLAY / STOP, F3, Pad 1…)
        // small at the bottom. Assigned: only the assignment, centred, with the name hidden
        // (the macropad firmware ignores the printed functions anyway).
        // With a title, the title keeps the same size as without an icon (at the bottom,
        // broken into two lines when it is too long for one) and the icon takes the room
        // left above it.
        const textSize = big ? 18 : 12;
        const maxTW = c.w - 6;
        const pad = c.h * 0.1;
        const chars = tap ? [...tap] : [];
        const twoLines = Boolean(tap) && fit(tap, maxTW, textSize).text !== tap && chars.length >= 2;
        const lineSize = twoLines ? textSize - 1 : textSize;
        const lh = big ? 20 : 13;
        // Icon and title as one block, centred in the button, with no gap between them.
        const textH = lineSize * 1.2 + (twoLines ? lh : 0);
        const gap = 2;
        const iconRoom = tap ? c.h - 2 * pad - textH - gap : c.h * 0.38;
        const iconSize = Math.max(6, Math.min(c.w * 0.32, iconRoom, big ? 26 : 14));
        const blockTop = c.y + (c.h - (tap ? iconSize + gap + textH : iconSize)) / 2;
        const iconY = blockTop + iconSize / 2;
        const lastY = blockTop + iconSize + gap + textH - lineSize * 0.6;
        const ic = iconNode(icon, cx, iconY, iconSize);
        if (ic) {
          // Icon in the upper part, the title below it.
          g.append(ic);
          if (twoLines) {
            const half = Math.ceil(chars.length / 2);
            const ta = fitted(cx, lastY - lh, chars.slice(0, half).join(''), maxTW, lineSize, 'assign');
            const tb = fitted(cx, lastY, chars.slice(half).join(''), maxTW, lineSize, 'assign');
            ta.append(el('title', {}, tap));
            g.append(ta, tb);
          } else if (tap) {
            g.append(fitted(cx, lastY, tap, maxTW, lineSize, 'assign', 8));
          }
        } else if (tap) {
          const size = big ? 18 : 12, maxW = c.w - 6;
          const one = fit(tap, maxW, size);
          const chars = [...tap];
          if (one.text === tap || chars.length < 2 || c.h < 30) {
            g.append(fitted(cx, c.y + c.h / 2, tap, maxW, size, 'assign'));
          } else {
            // Too long for one line: break it in the middle and use two lines.
            const half = Math.ceil(chars.length / 2);
            const [a, b] = [chars.slice(0, half).join(''), chars.slice(half).join('')];
            const lh = big ? 20 : 13;
            const ta = fitted(cx, c.y + c.h / 2 - lh / 2, a, maxW, size - 1, 'assign');
            const tb = fitted(cx, c.y + c.h / 2 + lh / 2, b, maxW, size - 1, 'assign');
            ta.append(el('title', {}, tap));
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
