import {
  DEFAULT_INSTANCES, buildIndex, matchNote, learnInstance, connectedInstances, pickDefaultInstance, controlNotes,
} from './js/devices.js';
import { renderLayout } from './js/render.js';

const tauri = window.__TAURI__;
const LAYOUT_IDS = ['fm1', 'smc-pad-pocket'];
const STORE_KEY = 'padkey.instances.v1';
const LOG_MAX = 60;
const KNOB_FLASH_MS = 180;
// Profiles: only the common one (the "default profile" of Stream Deck) for now;
// app-specific ones come in stage 2.
const PROFILES = [{ id: 'common', name: '共通プロファイル' }];

/** A Material 3 style menu under `anchor`. items: {label, action, checked, disabled} or {divider}. */
function openMenu(anchor, items) {
  const menu = $('#menu');
  if (!menu.hidden && menu.dataset.anchor === anchor.id) { closeMenu(); return; }
  menu.replaceChildren(...items.map(it => {
    if (it.divider) { const d = document.createElement('div'); d.className = 'menu-divider'; return d; }
    const b = document.createElement('button');
    b.className = 'menu-item';
    b.setAttribute('role', 'menuitem');
    b.disabled = !!it.disabled;
    b.innerHTML = '<span class="check"></span><span class="txt"></span>';
    b.querySelector('.check').textContent = it.checked ? '✓' : '';
    b.querySelector('.txt').textContent = it.label;
    b.addEventListener('click', () => { closeMenu(); it.action?.(); });
    return b;
  }));
  const r = anchor.getBoundingClientRect();
  menu.style.left = `${r.left}px`;
  menu.style.top = `${r.bottom + 4}px`;
  menu.dataset.anchor = anchor.id;
  menu.hidden = false;
}

function closeMenu() {
  $('#menu').hidden = true;
}

const KIND_NAMES = { button: 'ボタン', knob: 'ノブ', key: '鍵盤', pad: 'パッド' };

// Sample labels for checking the look in a browser (?demo). Real assignments come in stage 1.
const DEMO = new URLSearchParams(location.search).has('demo') ? {
  'btn.FX': '取り消し', 'btn.SEL': '⌘⇧Z', 'btn.HOME': '保存', 'btn.PLAY/STOP': 'レイヤー新規',
  'key.53': 'ペン', 'key.55': '消しゴム', 'key.57': '塗り', 'key.60': 'ブラシサイズ大', 'key.54': '⌘C',
  'knob.KNOB1:cw': '拡大', 'knob.KNOB1:ccw': '縮小', 'knob.SELECT:cw': '回転',
  'pad.1': '保存', 'pad.2': '⌘Z', 'pad.6': 'スポイト',
} : {};

const state = {
  layouts: {},
  instances: loadInstances(),
  index: new Map(),
  ports: [],
  connected: new Set(),
  shownId: null, // the device on screen
  userPicked: false, // true once the user chose a device with the switcher
  selectedControl: null,
  profile: 'common',
  learning: null, // layout id while waiting for "press Pad 1"
  unmatched: null, // {layout, portName, channel, note}
};

function loadInstances() {
  try {
    const raw = localStorage.getItem(STORE_KEY);
    const list = raw ? JSON.parse(raw) : null;
    if (Array.isArray(list) && list.length) return list;
  } catch (e) {
    console.warn('PadKey: saved devices could not be read, using defaults', e);
  }
  return DEFAULT_INSTANCES.map(i => ({ ...i }));
}

function saveInstances() {
  try {
    localStorage.setItem(STORE_KEY, JSON.stringify(state.instances));
  } catch (e) {
    console.warn('PadKey: devices could not be saved', e);
  }
}

const $ = sel => document.querySelector(sel);
const isModelPort = (layout, name) => name.toLowerCase().includes(layout.match.port.toLowerCase());
const shown = () => state.instances.find(i => i.id === state.shownId) ?? null;

/** Recomputes connections and decides which device to show. */
function refresh() {
  state.index = buildIndex(state.instances, state.layouts);
  state.connected = connectedInstances(state.instances, state.layouts, state.ports);
  const current = shown();
  const keepUserChoice = state.userPicked && current;
  if (!keepUserChoice) {
    const next = pickDefaultInstance(state.instances, state.connected);
    if (next?.id !== state.shownId) state.selectedControl = null;
    state.shownId = next?.id ?? null;
  }
  renderTabs();
  renderStage();
  renderInspector();
  renderBanner();
}

function renderTabs() {
  const nav = $('#device-tabs');
  nav.replaceChildren(...state.instances.map(inst => {
    const b = document.createElement('button');
    const on = state.connected.has(inst.id);
    b.className = on ? 'on' : 'off';
    b.setAttribute('aria-pressed', String(inst.id === state.shownId));
    b.title = on ? '接続中' : '未接続';
    b.innerHTML = '<span class="dot"></span><span class="label"></span>';
    b.querySelector('.label').textContent = inst.name;
    b.addEventListener('click', () => {
      state.shownId = inst.id;
      state.userPicked = true;
      state.selectedControl = null;
      refresh();
    });
    return b;
  }));
}

function renderStage() {
  const inst = shown();
  const board = $('#board');
  board.replaceChildren();
  if (!inst) return;
  const layout = state.layouts[inst.layout];
  const on = state.connected.has(inst.id);
  $('#offline').hidden = on;
  board.classList.toggle('disconnected', !on);
  const svg = renderLayout(layout, key => DEMO[key] ?? null);
  svg.addEventListener('click', e => {
    const g = e.target.closest('.control');
    if (g && !g.classList.contains('inactive')) selectControl(g.dataset.control);
  });
  board.append(svg);
  markSelected();
}

function renderInspector() {
  const box = $('#inspector');
  const inst = shown();
  const layout = inst && state.layouts[inst.layout];
  const c = layout?.controls.find(x => x.id === state.selectedControl);
  if (!c) {
    box.innerHTML = '<p class="empty-state">図のボタン・鍵盤・ノブ・パッドを選ぶと、ここに割り当てが出ます。</p>';
    return;
  }
  const rows = controlNotes(c, inst.shift).map(n => {
    const key = n.dir ? `${c.id}:${n.dir}` : c.id;
    const what = n.dir === 'cw' ? '右に回す' : n.dir === 'ccw' ? '左に回す' : '押す';
    return `<div class="insp-row"><span class="insp-k">${what}</span><span class="insp-v"></span><span class="insp-n">ノート ${n.note}</span></div>`;
  }).join('');
  box.innerHTML = `<div class="insp-head"><span class="insp-kind"></span><span class="insp-name"></span></div>${rows}
    <p class="empty-state">割り当ての設定は次の段階で作ります。</p>`;
  box.querySelector('.insp-kind').textContent = KIND_NAMES[c.kind] ?? c.kind;
  box.querySelector('.insp-name').textContent = c.label;
  const keys = controlNotes(c, inst.shift).map(n => (n.dir ? `${c.id}:${n.dir}` : c.id));
  box.querySelectorAll('.insp-v').forEach((v, i) => { v.textContent = DEMO[keys[i]] ?? '未設定'; });
}

function selectControl(id) {
  state.selectedControl = state.selectedControl === id ? null : id;
  markSelected();
  renderInspector();
}

function markSelected() {
  document.querySelectorAll('.selected[data-control]').forEach(e => e.classList.remove('selected'));
  if (!state.selectedControl) return;
  document.querySelectorAll(`[data-control="${CSS.escape(state.selectedControl)}"]`).forEach(e => e.classList.add('selected'));
}

function renderBanner() {
  const b = $('#banner');
  if (state.learning) {
    const layout = state.layouts[state.learning];
    b.hidden = false;
    b.querySelector('.msg').textContent = `登録したい ${layout.name} の Pad 1 を押してください。`;
    b.querySelector('.act').hidden = true;
    return;
  }
  if (state.unmatched) {
    const u = state.unmatched;
    b.hidden = false;
    b.querySelector('.msg').textContent =
      `${u.layout.name} から、どの図にもないノート ${u.note}（チャンネル ${u.channel}）が届きました。もう 1 台つないでいる場合は登録してください。`;
    b.querySelector('.act').hidden = false;
    return;
  }
  b.hidden = true;
}

/** Lights a control (and its row) on the shown device. Other devices are not drawn. */
function flash(instanceId, controlId, dir, on) {
  if (instanceId !== state.shownId) return;
  const targets = document.querySelectorAll(`[data-control="${CSS.escape(controlId)}"]`);
  const arrow = dir ? document.querySelector(`#board [data-control="${CSS.escape(controlId)}"] [data-dir="${dir}"]`) : null;
  if (dir) {
    targets.forEach(t => t.classList.add('hit'));
    arrow?.classList.add('hit');
    setTimeout(() => { targets.forEach(t => t.classList.remove('hit')); arrow?.classList.remove('hit'); }, KNOB_FLASH_MS);
  } else {
    targets.forEach(t => t.classList.toggle('hit', on));
  }
}

function log(line, cls) {
  const ul = $('#log');
  const li = document.createElement('li');
  if (cls) li.className = cls;
  li.textContent = `${new Date().toLocaleTimeString('ja-JP', { hour12: false })}  ${line}`;
  li.title = li.textContent;
  ul.prepend(li);
  while (ul.children.length > LOG_MAX) ul.lastChild.remove();
}

function onMidi(ev) {
  const m = ev.message;
  if (m.kind !== 'noteOn' && m.kind !== 'noteOff') return;
  const on = m.kind === 'noteOn';

  if (state.learning && on) {
    const layout = state.layouts[state.learning];
    if (isModelPort(layout, ev.portName)) {
      const inst = learnInstance(state.instances, layout, m.channel, m.note);
      state.instances.push(inst);
      state.learning = null;
      state.unmatched = null;
      saveInstances();
      refresh();
      log(`${inst.name} を登録しました（Pad 1 = ノート ${m.note}）`, 'info');
      return;
    }
  }

  const hit = matchNote(state.instances, state.layouts, state.index, ev.portName, m.channel, m.note);
  const raw = `${ev.portName} ch${m.channel} ノート${m.note} ${on ? 'オン' : 'オフ'} vel${m.velocity}`;
  if (hit && hit.instance) {
    flash(hit.instance.id, hit.control.id, hit.dir, on);
    if (on) {
      const dir = hit.dir === 'cw' ? ' 右回し' : hit.dir === 'ccw' ? ' 左回し' : '';
      log(`${hit.instance.name} ▸ ${hit.control.label}${dir}  (${raw})`);
    }
    return;
  }
  if (hit && hit.unmatchedLayout && on) {
    state.unmatched = { layout: hit.unmatchedLayout, portName: ev.portName, channel: m.channel, note: m.note };
    renderBanner();
  }
  if (on) log(raw, 'raw');
}

async function main() {
  for (const id of LAYOUT_IDS) {
    const res = await fetch(`layouts/${id}.json`);
    if (!res.ok) throw new Error(`layout ${id} could not be loaded (${res.status})`);
    state.layouts[id] = await res.json();
  }
  $('#banner .act').addEventListener('click', () => {
    state.learning = state.unmatched.layout.id;
    state.unmatched = null;
    renderBanner();
  });
  $('#banner .cancel').addEventListener('click', () => {
    state.learning = null;
    state.unmatched = null;
    renderBanner();
  });
  $('#add-device').addEventListener('click', e => openMenu(e.currentTarget, [
    { label: 'SMC-PAD Pocket をもう 1 台登録', action: () => { state.learning = 'smc-pad-pocket'; renderBanner(); } },
  ]));
  $('#profile-btn').addEventListener('click', e => openMenu(e.currentTarget, [
    ...PROFILES.map(p => ({ label: p.name, checked: p.id === state.profile, action: () => { state.profile = p.id; $('#profile-name').textContent = p.name; } })),
    { divider: true },
    { label: 'アプリ別のプロファイル（次の段階で追加）', disabled: true },
  ]));
  document.addEventListener('click', e => { if (!e.target.closest('#menu, [aria-haspopup="menu"]')) closeMenu(); });
  document.addEventListener('keydown', e => { if (e.key === 'Escape') closeMenu(); });

  if (!tauri) {
    refresh();
    log('アプリの外で開いているため、MIDI は受け取れません。', 'info');
    return;
  }
  state.ports = await tauri.core.invoke('midi_ports');
  refresh();
  await tauri.event.listen('ports', e => { state.ports = e.payload; refresh(); });
  await tauri.event.listen('midi', e => onMidi(e.payload));
  log('MIDI の受信を始めました。機器のボタンを押すと図が光ります。', 'info');
}

main().catch(e => {
  console.error(e);
  log('起動できませんでした: ' + e.message, 'error');
});
