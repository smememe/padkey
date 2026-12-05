import {
  DEFAULT_INSTANCES, buildIndex, matchNote, portMatches, firstNote, learnInstance, connectedInstances, pickDefaultInstance, controlNotes, shouldRemindPermission,
} from './js/devices.js';
import { renderLayout } from './js/render.js';
import { ICON_GROUPS, ICONS } from './js/icon-data.js';
import { isMacosPlatform, setIsMacos, shortcutText, isImeKey } from './js/keys.js';
import { actionBody, actionText, blankAction, cancelCountdown, typeChips } from './js/actions-ui.js';

const tauri = window.__TAURI__;
const LAYOUT_IDS = ['fm1', 'smc-pad-pocket'];
const OLD_DEVICES_KEY = 'padkey.instances.v1'; // stage 0 kept devices in the browser storage
const LOG_MAX = 60;
const KNOB_FLASH_MS = 180;
const KIND_NAMES = { button: 'ボタン', knob: 'ノブ', key: '鍵盤', pad: 'パッド' };

// ---------- backend (Tauri, or an in-memory stand-in when the page is opened in a browser) ----------

const backend = tauri ? {
  getConfig: () => tauri.core.invoke('get_config'),
  setBinding: (key, binding, profile) => tauri.core.invoke('set_binding', { profile, key, binding }),
  setProfiles: profiles => tauri.core.invoke('set_profiles', { profiles }),
  setDevices: devices => tauri.core.invoke('set_devices', { devices }),
  getAppSettings: () => tauri.core.invoke('get_app_settings'),
  setAutostart: on => tauri.core.invoke('set_autostart', { on }),
  setShowInDock: on => tauri.core.invoke('set_show_in_dock', { on }),
  setLongPressMs: ms => tauri.core.invoke('set_long_press_ms', { ms }),
  checkUpdate: () => tauri.core.invoke('check_update'),
  openReleaseUrl: url => tauri.core.invoke('open_release_url', { url }),
  accessibility: prompt => tauri.core.invoke('accessibility', { prompt }),
  ports: () => tauri.core.invoke('midi_ports'),
  mousePosition: () => tauri.core.invoke('mouse_position'),
  tryAction: (action, delayMs, opts = {}) => {
    remindPermissionIfNeeded();
    return tauri.core.invoke('try_action', {
      action,
      delayMs,
      isCommon: !!opts.isCommon,
      profileApp: opts.profileApp ?? null,
    });
  },
  pickPath: () => tauri.core.invoke('pick_path'),
  pickApp: () => tauri.core.invoke('pick_app'),
  exportConfig: () => tauri.core.invoke('export_config'),
  importConfig: () => tauri.core.invoke('import_config'),
  exportProfiles: profileId => tauri.core.invoke('export_profiles', { profileId: profileId ?? null }),
  importProfiles: () => tauri.core.invoke('import_profiles'),
  runningApps: () => tauri.core.invoke('running_apps'),
  appMenus: pid => tauri.core.invoke('app_menus', { pid }),
  appIcon: name => tauri.core.invoke('app_icon', { name }),
} : (() => {
  const MOCK_ICONS = {
    'CLIP STUDIO PAINT': 'data:image/png;base64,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',
    'Adobe Photoshop 2026': 'data:image/png;base64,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',
    'Finder': 'data:image/png;base64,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',
  };
  const params = new URLSearchParams(location.search);
  const demo = params.has('demo');
  let mockTrusted = !params.has('untrusted');
  const k = (key, mods = []) => ({ type: 'key', key, mods, hold: false });
  const config = {
    format: 'padkey-config', version: 1, longPressMs: 300, devices: DEFAULT_INSTANCES.filter(i => demo || i.layout === 'fm1').map(i => ({ ...i })),
    profiles: [
      { id: 'common', name: '共通プロファイル', bindings: demo ? {
        'fm1/knob.KNOB1:cw': { label: '拡大', press: k('Equal', ['cmd']) },
        'fm1/knob.KNOB1:ccw': { label: '縮小', press: k('Minus', ['cmd']) },
        'fm1/btn.OCT−': { label: 'ブラシ縮小', press: k('BracketLeft') },
        'fm1/btn.OCT+': { label: 'ブラシ拡大', press: k('BracketRight') },
        'fm1/btn.FX': { label: '取り消し', press: k('KeyZ', ['cmd']) },
        'fm1/btn.SEL': { press: k('KeyZ', ['cmd', 'shift']) },
        'fm1/btn.HOME': { label: '保存', icon: 'save', press: k('KeyS', ['cmd']), longLabel: '別名で保存', longIcon: 'copy', longPress: k('KeyS', ['cmd', 'shift']) },
        'fm1/btn.REC': { longLabel: '書き出し', longPress: k('KeyE', ['cmd', 'shift']) },
        'fm1/key.53': { label: 'ペン', icon: 'pen', press: k('KeyP'), longLabel: '鉛筆', longIcon: 'pencil', longPress: k('KeyB') },
        'fm1/key.55': { label: '消しゴム', press: k('KeyE') },
        'fm1/key.60': { label: 'スポイト', press: { type: 'key', key: 'AltLeft', mods: [], hold: true } },
        'smc-1/pad.1': { label: '取り消し', icon: 'undo-2', press: k('KeyZ', ['cmd']), longLabel: 'やり直し', longIcon: 'redo-2', longPress: k('KeyZ', ['cmd', 'shift']) },
      } : {} },
      ...(demo ? [{
        id: 'app:clip-studio-paint',
        name: 'CLIP STUDIO PAINT',
        app: 'CLIP STUDIO PAINT',
        bindings: {
          'fm1/key.53': { label: 'Gペン', press: k('KeyP') },
          'fm1/btn.SEL': { label: '左右反転', press: { type: 'menu', path: ['表示', '回転・反転', '左右反転'] } },
        },
      }] : []),
    ],
  };
  let mockAutostart = false;
  return {
    getConfig: async () => ({ config: structuredClone(config), path: '(ブラウザ表示・保存されません)', problem: null }),
    setBinding: async (key, binding, profileId = 'common') => {
      const p = config.profiles.find(x => x.id === profileId) ?? config.profiles[0];
      const b = p.bindings;
      if (binding) b[key] = binding; else delete b[key];
      return structuredClone(config);
    },
    setProfiles: async profiles => { config.profiles = profiles; return structuredClone(config); },
    setDevices: async devices => { config.devices = devices; return structuredClone(config); },
    getAppSettings: async () => ({ autostart: mockAutostart, showInDock: !!config.showInDock, isMacos: true, version: '0.1.0' }),
    setAutostart: async on => { mockAutostart = !!on; return mockAutostart; },
    setShowInDock: async on => { config.showInDock = !!on; return structuredClone(config); },
    setLongPressMs: async ms => { config.longPressMs = ms; return structuredClone(config); },
    checkUpdate: async () => ({ current: '0.1.0', latest: 'v0.1.0', hasUpdate: false, url: 'https://github.com/smememe/padkey/releases' }),
    openReleaseUrl: async url => { window.open(url, '_blank', 'noopener'); },
    accessibility: async prompt => { if (prompt) mockTrusted = true; return mockTrusted; },
    ports: async () => (demo ? [{ id: 'fm1', name: 'FM-1' }] : []),
    mousePosition: async () => [640, 400],
    tryAction: async () => { remindPermissionIfNeeded(); throw new Error('ブラウザ表示では実行できません'); },
    pickPath: async () => '/Applications/TextEdit.app',
    pickApp: async () => 'Safari',
    exportProfiles: async profileId => {
      const now = new Date();
      const ymd = `${now.getFullYear()}${String(now.getMonth() + 1).padStart(2, '0')}${String(now.getDate()).padStart(2, '0')}`;
      const list = profileId ? config.profiles.filter(p => p.id === profileId) : config.profiles;
      const blob = new Blob([JSON.stringify({ format: 'padkey-profiles', version: 1, profiles: list }, null, 2)], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = profileId ? `padkey-profile-${list[0]?.name ?? 'profile'}-${ymd}.json` : `padkey-profiles-${ymd}.json`;
      a.click();
      URL.revokeObjectURL(url);
      return a.download;
    },
    importProfiles: async () => null,
    runningApps: async () => [
      { pid: 101, name: 'CLIP STUDIO PAINT', icon: MOCK_ICONS['CLIP STUDIO PAINT'] },
      { pid: 102, name: 'Adobe Photoshop 2026', icon: MOCK_ICONS['Adobe Photoshop 2026'] },
      { pid: 103, name: 'Finder', icon: MOCK_ICONS['Finder'] },
    ],
    appIcon: async name => MOCK_ICONS[name] ?? null,
    appMenus: async pid => {
      if (pid === 103) {
        return [
          { title: 'ファイル', enabled: true, children: [
            { title: '新規 Finder ウインドウ', enabled: true, children: [] },
            { title: '新規フォルダ', enabled: true, children: [] },
            { title: '複製', enabled: false, children: [] },
          ] },
          { title: '表示', enabled: true, children: [
            { title: 'アイコン', enabled: true, children: [] },
            { title: 'リスト', enabled: true, children: [] },
          ] },
        ];
      }
      return [
        { title: 'ファイル', enabled: true, children: [
          { title: '新規…', enabled: true, children: [] },
          { title: '保存', enabled: true, children: [] },
          { title: '別名で保存…', enabled: true, children: [] },
          { title: '書き出し (単一レイヤー)', enabled: true, children: [
            { title: '.png (PNG)…', enabled: true, children: [] },
            { title: '.jpg (JPEG)…', enabled: true, children: [] },
          ] },
        ] },
        { title: '編集', enabled: true, children: [
          { title: '取り消し', enabled: true, children: [] },
          { title: 'やり直し', enabled: false, children: [] },
          { title: '変形', enabled: true, children: [
            { title: '拡大・縮小・回転…', enabled: true, children: [] },
            { title: '自由変形…', enabled: true, children: [] },
            { title: '左右反転', enabled: true, children: [] },
          ] },
        ] },
        { title: 'レイヤー', enabled: true, children: [
          { title: '新規レイヤー', enabled: true, children: [
            { title: 'ラスターレイヤー…', enabled: true, children: [] },
            { title: 'ベクターレイヤー…', enabled: true, children: [] },
            { title: 'トーン…', enabled: false, children: [] },
          ] },
          { title: 'レイヤーを複製', enabled: true, children: [] },
          { title: '下のレイヤーと結合', enabled: false, children: [] },
        ] },
      ];
    },
  };
})();

// ---------- state ----------

const state = {
  layouts: {},
  config: null,
  configPath: '',
  index: new Map(),
  ports: [],
  connected: new Set(),
  shownId: null, // the device on screen
  userPicked: false, // true once the user chose a device with the switcher
  selectedControl: null,
  profile: 'common',
  learning: null, // layout id while waiting for "press Pad 1"
  unmatched: null, // {layout, portName, channel, note}
  trusted: true, // Accessibility permission (macOS)
  permDismissed: false, // true after the user dismissed the startup permission modal with "あとで"
  permReminded: false, // true once the modal was re-shown after "あとで" (at most once per launch)
  recording: null, // AbortController while a shortcut is being recorded
  drafts: new Map(), // `${bindingKey}|press` -> an action still being filled in (not saved yet)
  openLong: new Set(), // binding keys whose long-press section the user opened
  appIcons: new Map(), // appName -> icon data URL (`data:image/png;base64,...`)
  swapMode: false, // true while drag-to-swap mode is active on the device board
  clipboard: null, // { isKnob: boolean, data: object } copied from a control via right-click
  isMacos: isMacosPlatform(),
};

const $ = sel => document.querySelector(sel);
const isModelPort = (layout, name) => portMatches(layout, name);
const instances = () => state.config?.devices ?? [];
const shown = () => instances().find(i => i.id === state.shownId) ?? null;
const profiles = () => state.config?.profiles ?? [];
const profile = () => profiles().find(p => p.id === state.profile) ?? profiles()[0];
const commonProfile = () => profiles().find(p => p.id === 'common') ?? profiles()[0];
const isCommonProfile = () => state.profile === 'common';
/** Direct binding on the currently edited profile (without fallback). */
const ownBindingOf = key => profile()?.bindings[key] ?? null;
/** Binding on the common profile (when viewing an app-specific profile). */
const commonBindingOf = key => (isCommonProfile() ? null : commonProfile()?.bindings[key] ?? null);
/** Effective binding for display: own binding if set, otherwise inherited from common. */
const bindingOf = key => ownBindingOf(key) ?? commonBindingOf(key) ?? null;
const isInherited = key => !isCommonProfile() && !ownBindingOf(key) && !!commonBindingOf(key);

/** Text written on a control for a binding key: string for tap-only, {tap, long, inherited} when long-press or inherited, or null. */
function displayText(key) {
  const b = bindingOf(key);
  if (!b) return null;
  const inherited = isInherited(key);
  // A title without an action is still shown, greyed out, so the owner sees it does nothing yet.
  const tap = b.press ? (b.label || actionText(b.press)) : (b.label || null);
  const icon = b.icon || null;
  const tapNoAction = !b.press && Boolean(b.label || icon);
  const long = b.longPress ? (b.longLabel || actionText(b.longPress)) : (b.longLabel || null);
  const longIcon = b.longIcon && Object.hasOwn(ICONS, b.longIcon) ? b.longIcon : null;
  const longNoAction = !b.longPress && Boolean(b.longLabel || longIcon);
  if (!tap && !long && !icon && !longIcon) return null;
  if (!long && !longIcon && !inherited && !icon && !tapNoAction) return tap;
  return { tap, long, inherited, icon, longIcon, tapNoAction, longNoAction };
}

// ---------- menus and messages ----------

/** A Material 3 style menu under `anchor`. items: {label, icon, action, checked, disabled} or {divider}. */
function openMenu(anchor, items) {
  stopRecording();
  const menu = $('#menu');
  if (!menu.hidden && menu.dataset.anchor === anchor.id) { closeMenu(); return; }
  menu.replaceChildren(...items.map(it => {
    if (it.divider) { const d = document.createElement('div'); d.className = 'menu-divider'; return d; }
    const b = document.createElement('button');
    b.className = 'menu-item';
    b.setAttribute('role', 'menuitem');
    b.disabled = !!it.disabled;
    const chk = document.createElement('span');
    chk.className = 'check';
    chk.textContent = it.checked ? '✓' : '';
    b.append(chk);
    if (it.icon) {
      const img = document.createElement('img');
      img.className = 'app-icon';
      img.src = it.icon;
      img.alt = '';
      b.append(img);
    }
    const txt = document.createElement('span');
    txt.className = 'txt';
    txt.textContent = it.label;
    b.append(txt);
    b.addEventListener('click', () => { closeMenu(); it.action?.(); });
    return b;
  }));
  menu.dataset.anchor = anchor.id;
  menu.hidden = false;
  placeMenu(menu, anchor.getBoundingClientRect());
}

/** Keeps the menu inside the window: opens upward when there is more room above, scrolls when still too tall. */
function placeMenu(menu, r) {
  const MARGIN = 8;
  const GAP = 4;
  menu.style.maxHeight = '';
  menu.scrollTop = 0;
  const below = window.innerHeight - r.bottom - GAP - MARGIN;
  const above = r.top - GAP - MARGIN;
  const natural = menu.scrollHeight;
  const up = natural > below && above > below;
  const room = Math.max(up ? above : below, 0);
  menu.style.maxHeight = `${room}px`;
  const height = Math.min(natural, room);
  menu.style.top = `${up ? r.top - GAP - height : r.bottom + GAP}px`;
  const left = Math.min(r.left, window.innerWidth - menu.offsetWidth - MARGIN);
  menu.style.left = `${Math.max(left, MARGIN)}px`;
}

function closeMenu() {
  $('#menu').hidden = true;
}

let toastTimer = null;
function toast(message) {
  const t = $('#toast');
  t.textContent = message;
  t.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { t.hidden = true; }, 5000);
}

// ---------- rendering ----------

function iconForProfile(p) {
  if (!p || p.id === 'common') return null;
  const appName = p.app || p.name;
  return state.appIcons.get(appName) ?? null;
}

async function ensureProfileIcons() {
  let changed = false;
  for (const p of profiles()) {
    if (p.id === 'common') continue;
    const appName = p.app || p.name;
    if (!appName || state.appIcons.has(appName)) continue;
    state.appIcons.set(appName, null);
    try {
      const icon = await backend.appIcon?.(appName);
      if (icon) {
        state.appIcons.set(appName, icon);
        changed = true;
      }
    } catch {
      /* ignore icon lookup error */
    }
  }
  if (changed) updateProfileButton();
}

function updateProfileButton() {
  const curProf = profile();
  if (!curProf) return;
  $('#profile-name').textContent = curProf.name;
  const iconEl = $('#profile-icon');
  if (!iconEl) return;
  const icon = iconForProfile(curProf);
  if (icon) {
    iconEl.src = icon;
    iconEl.hidden = false;
  } else {
    iconEl.removeAttribute('src');
    iconEl.hidden = true;
  }
}

function refresh() {
  if (!profiles().some(p => p.id === state.profile)) {
    state.profile = 'common';
  }
  if (state.config) prefs.set('profile', state.profile);
  updateProfileButton();
  ensureProfileIcons();
  state.index = buildIndex(instances(), state.layouts);
  state.connected = connectedInstances(instances(), state.layouts, state.ports);
  const current = shown();
  if (!(state.userPicked && current)) {
    const next = pickDefaultInstance(instances(), state.connected);
    if (next?.id !== state.shownId) state.selectedControl = null;
    state.shownId = next?.id ?? null;
  }
  if (state.userPicked && state.shownId) prefs.set('device', state.shownId);
  renderTabs();
  renderStage();
  renderList();
  renderInspector();
  renderBanner();
}

let openDeviceMenuFor = null;

function renderTabs() {
  $('#device-tabs').replaceChildren(...instances().map(inst => {
    const on = state.connected.has(inst.id);
    const active = inst.id === state.shownId;
    const wrap = document.createElement('div');
    wrap.className = 'seg-tab ' + (on ? 'on' : 'off') + (active ? ' active' : '');

    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'seg-main';
    b.setAttribute('aria-pressed', String(active));
    b.title = on ? '接続中' : '未接続';
    b.innerHTML = '<span class="dot"></span><span class="label"></span>';
    b.querySelector('.label').textContent = inst.name;
    b.addEventListener('click', () => {
      stopRecording();
      state.shownId = inst.id;
      state.userPicked = true;
      state.selectedControl = null;
      refresh();
    });

    const more = document.createElement('button');
    more.type = 'button';
    more.id = `device-more-${inst.id}`;
    more.className = 'seg-more';
    more.setAttribute('aria-haspopup', 'menu');
    more.setAttribute('aria-label', `${inst.name} のメニュー`);
    more.title = `${inst.name} の名前変更・削除`;
    more.innerHTML = '<svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true"><circle cx="6" cy="12" r="1.7"/><circle cx="12" cy="12" r="1.7"/><circle cx="18" cy="12" r="1.7"/></svg>';
    more.addEventListener('click', e => {
      e.stopPropagation();
      openDeviceMenuFor?.(more, inst);
    });

    wrap.append(b, more);
    return wrap;
  }));
}

function renderStage() {
  const inst = shown();
  const board = $('#board');
  board.replaceChildren();
  const swapBtn = $('#swap-mode-btn');
  if (swapBtn) {
    swapBtn.hidden = !inst;
    swapBtn.setAttribute('aria-checked', String(state.swapMode));
  }
  board.classList.toggle('swap-mode', state.swapMode);
  if (state.learning) {
    renderLearningBoard(board, state.layouts[state.learning]);
    return;
  }
  if (!inst) return;
  const layout = state.layouts[inst.layout];
  const on = state.connected.has(inst.id);
  $('#offline').hidden = on;
  board.classList.toggle('disconnected', !on);
  const svg = renderLayout(layout, key => displayText(`${inst.id}/${key}`));
  svg.addEventListener('click', e => {
    if (state.swapMode) return;
    const g = e.target.closest('.control');
    if (g && !g.classList.contains('inactive')) selectControl(g.dataset.control);
  });
  svg.addEventListener('contextmenu', e => {
    const g = e.target.closest('.control');
    if (!g || g.classList.contains('inactive')) return;
    e.preventDefault();
    const ctrl = layout.controls.find(c => c.id === g.dataset.control);
    if (ctrl) openControlContextMenu(e.clientX, e.clientY, inst, ctrl);
  });
  if (state.swapMode) {
    setupSwapDrag(svg, inst, layout);
  }
  board.append(svg);
  markSelected();
}

/**
 * Windows (WebView2) keeps browser shortcuts: print, find, reload, zoom, back. They make no sense in
 * an app with a fixed window, so they are swallowed here. The shortcut recorder listens in the capture
 * phase and stops the event first, so recording Ctrl+P etc. still works; editing keys (copy, paste…)
 * are not touched.
 */
function blockBrowserKeys() {
  const CTRL_KEYS = new Set(['KeyP', 'KeyF', 'KeyG', 'KeyR', 'KeyU', 'KeyJ', 'KeyH', 'Equal', 'Minus', 'Digit0', 'NumpadAdd', 'NumpadSubtract', 'Numpad0']);
  const PLAIN_KEYS = new Set(['F3', 'F5', 'F7', 'BrowserBack', 'BrowserForward', 'BrowserRefresh']);
  window.addEventListener('keydown', e => {
    if (isMacosPlatform()) return;
    const ctrl = e.ctrlKey && !e.altKey && !e.metaKey;
    const block = (ctrl && CTRL_KEYS.has(e.code))
      || PLAIN_KEYS.has(e.code)
      || (e.altKey && (e.code === 'ArrowLeft' || e.code === 'ArrowRight'));
    if (block) e.preventDefault();
  });
  // Ctrl + mouse wheel would zoom the whole window.
  window.addEventListener('wheel', e => {
    if (!isMacosPlatform() && e.ctrlKey) e.preventDefault();
  }, { passive: false });
}

/** While registering a unit: the model's figure with the control to press (Pad 1) blinking. */
function renderLearningBoard(board, layout) {
  $('#offline').hidden = true;
  board.classList.remove('disconnected');
  const svg = renderLayout(layout, () => '');
  const note = firstNote(layout);
  const target = layout.controls.find(c => !c.inactive && c.kind !== 'knob' && c.note === note);
  if (target) svg.querySelector(`[data-control="${CSS.escape(target.id)}"]`)?.classList.add('learn-target');
  board.append(svg);
}

/** Drag-and-drop swap on the SVG board while swapMode is active. */
function setupSwapDrag(svg, inst, layout) {
  let dragFrom = null;
  let dragFromEl = null;
  let hoverTarget = null;
  let hoverTargetEl = null;

  const clearDrag = () => {
    dragFromEl?.classList.remove('drag-source');
    hoverTargetEl?.classList.remove('drag-target');
    dragFrom = null;
    dragFromEl = null;
    hoverTarget = null;
    hoverTargetEl = null;
  };

  svg.addEventListener('pointerdown', e => {
    if (e.button !== 0) return;
    const g = e.target.closest('.control');
    if (!g || g.classList.contains('inactive')) return;
    const c = layout.controls.find(x => x.id === g.dataset.control);
    if (!c) return;
    e.preventDefault();
    dragFrom = c;
    dragFromEl = g;
    g.classList.add('drag-source');
    try { svg.setPointerCapture(e.pointerId); } catch { /* ignore */ }
  });

  svg.addEventListener('pointermove', e => {
    if (!dragFrom) return;
    const hitEl = document.elementFromPoint(e.clientX, e.clientY)?.closest('.control');
    const hitCtrl = hitEl && !hitEl.classList.contains('inactive')
      ? layout.controls.find(x => x.id === hitEl.dataset.control)
      : null;
    const compatible = hitCtrl && hitCtrl.id !== dragFrom.id && (hitCtrl.kind === 'knob') === (dragFrom.kind === 'knob');
    if (hoverTargetEl && hoverTargetEl !== hitEl) {
      hoverTargetEl.classList.remove('drag-target');
      hoverTargetEl = null;
      hoverTarget = null;
    }
    if (compatible) {
      hoverTarget = hitCtrl;
      hoverTargetEl = hitEl;
      hitEl.classList.add('drag-target');
    }
  });

  const finish = async () => {
    if (!dragFrom) return;
    const from = dragFrom;
    const to = hoverTarget;
    clearDrag();
    if (to) await swapControls(inst, from, to);
  };

  svg.addEventListener('pointerup', finish);
  svg.addEventListener('pointercancel', clearDrag);
}

/** Swaps all bindings (tap + long press, or cw + ccw for knobs) between two compatible controls. */
async function swapControls(inst, a, b) {
  stopRecording();
  const isKnob = a.kind === 'knob';
  const suffixes = isKnob ? [':cw', ':ccw'] : [''];
  let swapped = false;
  try {
    for (const s of suffixes) {
      const kA = `${inst.id}/${a.id}${s}`;
      const kB = `${inst.id}/${b.id}${s}`;
      const valA = ownBindingOf(kA);
      const valB = ownBindingOf(kB);
      if (!valA && !valB) continue;
      state.config = await backend.setBinding(kA, valB ?? null, state.profile);
      state.config = await backend.setBinding(kB, valA ?? null, state.profile);
      for (const k of [kA, kB]) for (const w of ['press', 'longPress']) state.drafts.delete(`${k}|${w}`);
      swapped = true;
    }
    if (swapped) {
      log(`${a.label} と ${b.label} の割り当てを入れ替えました`, 'info');
    } else if (state.profile !== 'common') {
      toast('共通プロファイルから引き継いでいる割り当ては、共通プロファイルで入れ替えてください');
    }
  } catch (e) {
    toast(`入れ替えられませんでした: ${e}`);
  }
  refresh();
}

/** Right-click context menu on a control: Copy / Paste / Clear. */
function openControlContextMenu(x, y, inst, ctrl) {
  const isKnob = ctrl.kind === 'knob';
  const suffixes = isKnob ? [':cw', ':ccw'] : [''];
  const keys = suffixes.map(s => `${inst.id}/${ctrl.id}${s}`);
  const hasOwn = keys.some(k => !!ownBindingOf(k));
  const hasEffective = keys.some(k => !!bindingOf(k));
  const canPaste = !!state.clipboard && state.clipboard.isKnob === isKnob;

  const items = [
    {
      label: 'コピー',
      disabled: !hasEffective,
      action: () => {
        const data = {};
        for (const s of suffixes) {
          const b = bindingOf(`${inst.id}/${ctrl.id}${s}`);
          if (b) data[s] = structuredClone(b);
        }
        state.clipboard = { isKnob, data };
        log(`${ctrl.label} の割り当てをコピーしました`, 'info');
      },
    },
    {
      label: '貼り付け',
      disabled: !canPaste,
      action: async () => {
        if (!state.clipboard) return;
        stopRecording();
        try {
          for (const s of suffixes) {
            const k = `${inst.id}/${ctrl.id}${s}`;
            state.config = await backend.setBinding(k, state.clipboard.data[s] ?? null, state.profile);
            for (const w of ['press', 'longPress']) state.drafts.delete(`${k}|${w}`);
          }
          log(`${ctrl.label} に割り当てを貼り付けました`, 'info');
          refresh();
        } catch (e) {
          toast(`貼り付けられませんでした: ${e}`);
        }
      },
    },
    { divider: true },
    {
      label: '割り当てを消す',
      disabled: !hasOwn,
      action: async () => {
        stopRecording();
        if (prefs.get('confirmClear', true)) {
          const ok = await askConfirm(
            '割り当ての消去',
            `${ctrl.label} の割り当てを消しますか？元に戻せません。`,
            '消す',
            { skippable: true },
          );
          if (!ok) return;
          if ($('#confirm-skip')?.checked) prefs.set('confirmClear', false);
        }
        try {
          for (const k of keys) {
            state.config = await backend.setBinding(k, null, state.profile);
            for (const w of ['press', 'longPress']) state.drafts.delete(`${k}|${w}`);
          }
          log(`${ctrl.label} の割り当てを消しました`, 'info');
          refresh();
        } catch (e) {
          toast(String(e));
        }
      },
    },
  ];
  const menu = $('#menu');
  menu.hidden = true;
  // A zero-size anchor at the pointer; openMenu keeps the menu inside the window (flips up, scrolls).
  const dummyAnchor = { id: `ctx-${ctrl.id}`, getBoundingClientRect: () => ({ left: x, top: y - 4, bottom: y - 4 }) };
  openMenu(dummyAnchor, items);
}

// ---------- list of assignments (left column, opens and closes) ----------

const prefs = {
  get(key, fallback) { try { const v = localStorage.getItem('padkey.' + key); return v === null ? fallback : JSON.parse(v); } catch { return fallback; } },
  set(key, value) { try { localStorage.setItem('padkey.' + key, JSON.stringify(value)); } catch { /* not kept; fine */ } },
};

/** Classifies a control into its physical section on the unit (for grouping in the left list). */
function controlSection(c) {
  if (c.kind === 'knob') return { id: 'knobs', label: 'ノブ', color: 'var(--g-knob)' };
  if (c.kind === 'button') {
    if (c.w > c.h * 1.3) return { id: 'left-buttons', label: '上部左の 2 ボタン', color: 'var(--g-button)' };
    return { id: 'grid-buttons', label: '上部の 12 ボタン', color: 'var(--g-button)' };
  }
  if (c.kind === 'key') return { id: 'keys', label: '下の鍵盤ボタン', color: 'var(--g-key)' };
  if (c.kind === 'pad') return { id: 'pads', label: 'パッド', color: 'var(--g-button)' };
  return { id: 'other', label: 'その他', color: 'var(--md-outline)' };
}

/** Mini SVG icon for a section header showing the physical cluster shape. */
function sectionMiniSvg(sectionId) {
  switch (sectionId) {
    case 'knobs':
      return '<svg viewBox="0 0 16 14" width="16" height="14" aria-hidden="true"><circle cx="8" cy="7" r="5" fill="none" stroke="currentColor" stroke-width="1.5"/><line x1="8" y1="7" x2="8" y2="2.6" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>';
    case 'left-buttons':
      return '<svg viewBox="0 0 28 14" width="28" height="14" aria-hidden="true"><rect x="1.5" y="3.5" width="11" height="7" rx="2" fill="none" stroke="currentColor" stroke-width="1.5"/><rect x="15.5" y="3.5" width="11" height="7" rx="2" fill="none" stroke="currentColor" stroke-width="1.5"/></svg>';
    case 'grid-buttons':
      return '<svg viewBox="0 0 28 14" width="28" height="14" aria-hidden="true">'
        + [0, 1, 2, 3, 4, 5].map(i => `<rect x="${2 + i * 4.2}" y="2" width="3" height="4" rx=".8" fill="currentColor" opacity=".85"/><rect x="${2 + i * 4.2}" y="8" width="3" height="4" rx=".8" fill="currentColor" opacity=".85"/>`).join('')
        + '</svg>';
    case 'keys':
      return '<svg viewBox="0 0 18 14" width="18" height="14" aria-hidden="true"><rect x="3" y="1.5" width="4.2" height="11" rx="2.1" fill="none" stroke="currentColor" stroke-width="1.4"/><rect x="10.8" y="1.5" width="4.2" height="11" rx="2.1" fill="none" stroke="currentColor" stroke-width="1.4"/></svg>';
    case 'pads':
      return '<svg viewBox="0 0 20 14" width="20" height="14" aria-hidden="true">'
        + [0, 1].flatMap(r => [0, 1].map(c => `<rect x="${4 + c * 6.5}" y="${1.5 + r * 6}" width="5" height="5" rx="1" fill="none" stroke="currentColor" stroke-width="1.3"/>`)).join('')
        + '</svg>';
    default:
      return '';
  }
}

/**
 * TourBox Console-style shape icon drawn at the left of each row, matching the control's actual
 * geometry (round knob with rotation arrow, wide rectangle for OCT-/+, square for the 12 buttons,
 * vertical capsule for piano keys, large square for pads).
 */
function controlShapeSvg(c, suffix = '', isLong = false) {
  if (c.kind === 'knob') {
    if (!suffix) {
      return '<svg class="al-shape" viewBox="0 0 24 20" width="24" height="20" aria-hidden="true"><circle cx="12" cy="10" r="6" fill="rgba(208,188,255,.16)" stroke="currentColor" stroke-width="1.6"/><line x1="12" y1="10" x2="12" y2="5" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>';
    }
    const isCw = suffix === ':cw';
    // Circle knob + pointer + directional arc arrow
    const arc = isCw
      ? '<path d="M13 3.2 A8.5 8.5 0 0 1 20.2 11" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/><path d="M20.4 11.5 l-2.3-1.8 l3.3-.6 z" fill="currentColor"/>'
      : '<path d="M11 3.2 A8.5 8.5 0 0 0 3.8 11" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/><path d="M3.6 11.5 l2.3-1.8 l-3.3-.6 z" fill="currentColor"/>';
    return `<svg class="al-shape" viewBox="0 0 24 20" width="24" height="20" aria-hidden="true"><circle cx="12" cy="11" r="5.5" fill="rgba(208,188,255,.14)" stroke="currentColor" stroke-width="1.6"/><line x1="12" y1="11" x2="12" y2="6.3" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>${arc}</svg>`;
  }
  if (c.kind === 'button' && c.w > c.h * 1.3) {
    // Wide rectangular button (OCT- / OCT+)
    const split = isLong
      ? '<rect x="3" y="10" width="18" height="5.5" rx="1.5" fill="currentColor" opacity=".38"/><line x1="3" y1="10" x2="21" y2="10" stroke="currentColor" stroke-width="1" opacity=".7"/>'
      : '<rect x="3" y="4.5" width="18" height="11" rx="2.5" fill="currentColor" opacity=".16"/>';
    return `<svg class="al-shape" viewBox="0 0 24 20" width="24" height="20" aria-hidden="true">${split}<rect x="3" y="4.5" width="18" height="11" rx="2.5" fill="none" stroke="currentColor" stroke-width="1.6"/></svg>`;
  }
  if (c.kind === 'button') {
    // Square button (the 12-button cluster)
    const split = isLong
      ? '<rect x="5.5" y="10" width="13" height="6.5" rx="1.5" fill="currentColor" opacity=".38"/><line x1="5.5" y1="10" x2="18.5" y2="10" stroke="currentColor" stroke-width="1" opacity=".7"/>'
      : '<rect x="5.5" y="3.5" width="13" height="13" rx="2.5" fill="currentColor" opacity=".16"/>';
    return `<svg class="al-shape" viewBox="0 0 24 20" width="24" height="20" aria-hidden="true">${split}<rect x="5.5" y="3.5" width="13" height="13" rx="2.5" fill="none" stroke="currentColor" stroke-width="1.6"/></svg>`;
  }
  if (c.kind === 'key') {
    // Vertical capsule key (sharp keys slightly darker/higher cue)
    const isSharp = (c.label ?? '').includes('#');
    const fillOp = isSharp ? '.32' : '.14';
    const split = isLong
      ? '<rect x="7.5" y="10" width="9" height="8" rx="3.5" fill="currentColor" opacity=".42"/><line x1="7.5" y1="10" x2="16.5" y2="10" stroke="currentColor" stroke-width="1" opacity=".7"/>'
      : `<rect x="7.5" y="2" width="9" height="16" rx="4.5" fill="currentColor" opacity="${fillOp}"/>`;
    return `<svg class="al-shape" viewBox="0 0 24 20" width="24" height="20" aria-hidden="true">${split}<rect x="7.5" y="2" width="9" height="16" rx="4.5" fill="none" stroke="currentColor" stroke-width="1.6"/></svg>`;
  }
  if (c.kind === 'pad') {
    // Drum pad (crisp square)
    const split = isLong
      ? '<rect x="4.5" y="10" width="15" height="7.5" rx="1" fill="currentColor" opacity=".38"/><line x1="4.5" y1="10" x2="19.5" y2="10" stroke="currentColor" stroke-width="1" opacity=".7"/>'
      : '<rect x="4.5" y="2.5" width="15" height="15" rx="1.8" fill="currentColor" opacity=".16"/>';
    return `<svg class="al-shape" viewBox="0 0 24 20" width="24" height="20" aria-hidden="true">${split}<rect x="4.5" y="2.5" width="15" height="15" rx="1.8" fill="none" stroke="currentColor" stroke-width="1.6"/></svg>`;
  }
  return '';
}

/** One row per assignment of the shown device, in drawing order; a long press gets an indented row. */
function listRows(inst, layout) {
  const rows = [];
  for (const c of layout.controls) {
    if (c.inactive) continue;
    const section = controlSection(c);
    const keys = c.kind === 'knob' ? [[':cw', ' ↻'], [':ccw', ' ↺']] : [['', '']];
    for (const [suffix, arrow] of keys) {
      const fullKey = `${inst.id}/${c.id}${suffix}`;
      const b = bindingOf(fullKey);
      if (!b) continue;
      const inherited = isInherited(fullKey);
      const name = (c.label ?? c.id) + arrow;
      const icon = b.icon && Object.hasOwn(ICONS, b.icon) ? b.icon : null;
      const longIcon = b.longIcon && Object.hasOwn(ICONS, b.longIcon) ? b.longIcon : null;
      const hasTap = !!(b.press || b.label || icon);
      const hasLong = !!(b.longPress || b.longLabel || longIcon);
      if (hasTap) rows.push({ control: c, section, suffix, isLong: false, name, title: b.label ?? '', sum: b.press ? actionText(b.press) : '', long: false, inherited, icon });
      // A long press goes indented under its tap row; with no tap it stands on its own row.
      if (hasLong) rows.push({ control: c, section, suffix, isLong: true, name: hasTap ? '長押し' : `${name} 長押し`, title: b.longLabel ?? '', sum: b.longPress ? actionText(b.longPress) : '', long: hasTap, parent: name, inherited, icon: longIcon });
    }
  }
  return rows;
}

function renderList() {
  const pane = $('#list-pane');
  if (!pane || pane.hidden) return;
  const ul = $('#assign-list');
  const inst = shown();
  const layout = inst && state.layouts[inst.layout];
  const rows = layout ? listRows(inst, layout) : [];
  if (!rows.length) {
    const li = document.createElement('li');
    li.className = 'al-empty';
    li.textContent = inst ? 'まだ割り当てがありません。図の部品を選んで設定します。' : '機器がありません。';
    ul.replaceChildren(li);
    return;
  }
  const elements = [];
  let lastSectionId = null;
  let lastItemLi = null;
  let lastControlId = null;
  for (const r of rows) {
    if (r.section.id !== lastSectionId) {
      lastSectionId = r.section.id;
      lastItemLi = null;
      lastControlId = null;
      const header = document.createElement('li');
      header.className = 'al-group';
      header.style.setProperty('--g', r.section.color);
      const iconWrap = document.createElement('span');
      iconWrap.className = 'al-group-icon';
      iconWrap.innerHTML = sectionMiniSvg(r.section.id);
      const labelSpan = document.createElement('span');
      labelSpan.className = 'al-group-label';
      labelSpan.textContent = r.section.label;
      header.append(iconWrap, labelSpan);
      elements.push(header);
    }

    const row = document.createElement('div');
    row.className = 'al-row' + (r.long ? ' long' : '');

    const shapeWrap = document.createElement('span');
    shapeWrap.className = 'al-shape-wrap';
    shapeWrap.innerHTML = controlShapeSvg(r.control, r.suffix, r.isLong);

    const name = document.createElement('span');
    name.className = 'al-name';
    name.textContent = r.name;

    const what = document.createElement('span');
    what.className = 'al-what';
    what.textContent = r.title || (r.icon || r.sum ? '' : '—');
    if (r.icon) {
      const ic = iconSvg(r.icon, 13);
      ic.classList.add('al-icon');
      what.prepend(ic);
    }
    if (r.sum && r.title !== r.sum) {
      const sum = document.createElement('span');
      sum.className = 'al-sum' + (r.title ? '' : ' solo');
      sum.textContent = r.sum;
      what.append(sum);
    }
    const baseTitle = `${r.long ? r.parent + ' 長押し' : r.name}: ${[r.title, r.sum].filter(Boolean).join(' / ')}`;
    row.title = r.inherited ? `${baseTitle} (共通プロファイルから引き継ぎ)` : baseTitle;
    row.append(shapeWrap, name, what);

    // If this row belongs to the same physical control as the immediately preceding row
    // (a button's long-press row or a knob's left-turn row), place it inside the same bordered box.
    if (lastItemLi && lastControlId === r.control.id) {
      lastItemLi.classList.add('has-sub');
      row.classList.add('sub');
      lastItemLi.append(row);
      continue;
    }

    const li = document.createElement('li');
    li.className = 'al-item';
    li.dataset.control = r.control.id;
    if (r.inherited) li.classList.add('inherited');
    li.style.setProperty('--g', r.section.color);
    li.append(row);
    li.addEventListener('click', () => { if (state.selectedControl !== r.control.id) selectControl(r.control.id); });
    elements.push(li);
    lastItemLi = li;
    lastControlId = r.control.id;
  }
  ul.replaceChildren(...elements);
  markSelected();
}

function setListOpen(open) {
  $('#list-pane').hidden = !open;
  $('#workspace').classList.toggle('list-open', open);
  document.body.classList.toggle('list-open', open);
  $('#list-toggle').setAttribute('aria-pressed', String(open));
  // Common sidebar pattern: the open button sits in the app bar while closed, the close button in the pane header while open.
  $('#list-toggle').hidden = open;
  prefs.set('listOpen', open);
  renderList();
}

function setupList() {
  $('#list-toggle').addEventListener('click', () => setListOpen(true));
  $('#list-close').addEventListener('click', () => setListOpen(false));
  setListOpen(!!prefs.get('listOpen', false));
}

function selectControl(id) {
  stopRecording();
  state.selectedControl = state.selectedControl === id ? null : id;
  markSelected();
  renderInspector();
}

/**
 * Pressing a control on the unit opens its assignment: switches to that device and selects the
 * control. Not while a shortcut is being recorded or a text field is being typed in, so the
 * edit in progress is not lost.
 */
function jumpTo(instanceId, controlId) {
  if (state.recording) return;
  if (document.activeElement?.matches('input, textarea')) return;
  if (instanceId !== state.shownId) {
    state.shownId = instanceId;
    state.userPicked = true;
    state.selectedControl = controlId;
    refresh();
    return;
  }
  if (state.selectedControl === controlId) return;
  state.selectedControl = controlId;
  markSelected();
  renderInspector();
}

function markSelected() {
  document.querySelectorAll('.selected[data-control]').forEach(e => e.classList.remove('selected'));
  if (!state.selectedControl) return;
  document.querySelectorAll(`[data-control="${CSS.escape(state.selectedControl)}"]`).forEach(e => e.classList.add('selected'));
}

function renderInspector() {
  stopRecording();
  const box = $('#inspector');
  box.replaceChildren();
  if (!state.trusted) box.append(permissionCard());
  const inst = shown();
  const layout = inst && state.layouts[inst.layout];
  const c = layout?.controls.find(x => x.id === state.selectedControl);
  // × on an inherited action leaves a "pick a type" draft ({type: null}); once another control is
  // shown, drop it so the inherited action shows again (nothing was saved).
  const here = inst && c ? `${inst.id}/${c.id}` : null;
  for (const [k, d] of state.drafts) {
    if (!d?.type && !(here && (k.startsWith(`${here}|`) || k.startsWith(`${here}:`)))) state.drafts.delete(k);
  }
  if (!c) return;
  const head = document.createElement('div');
  head.className = 'insp-head ' + c.kind;
  head.innerHTML = '<span class="insp-kind"><span class="insp-shape"></span><span class="insp-kind-text"></span></span><span class="insp-name"></span>';
  head.querySelector('.insp-shape').innerHTML = controlShapeSvg(c, '', false);
  head.querySelector('.insp-kind-text').textContent = KIND_NAMES[c.kind] ?? c.kind;
  head.querySelector('.insp-name').textContent = c.label;
  box.append(head);

  for (const n of controlNotes(c, inst.shift)) {
    const key = `${inst.id}/${n.dir ? `${c.id}:${n.dir}` : c.id}`;
    const card = slotEditor(key, n, c.kind === 'knob');
    // On the line between "右に回す" and "左に回す": swap the two directions (owner 11-28).
    if (n.dir === 'ccw') card.prepend(knobSwapButton(`${inst.id}/${c.id}:cw`, key));
    box.append(card);
  }
}

/** Swaps the right-turn and left-turn bindings of a knob, for when they were set the wrong way round. */
function knobSwapButton(cwKey, ccwKey) {
  const btn = document.createElement('button');
  btn.className = 'knob-swap';
  btn.title = '右に回すと左に回すを入れ替える';
  btn.setAttribute('aria-label', '右に回すと左に回すを入れ替える');
  btn.innerHTML = '<svg viewBox="0 0 24 24" width="20" height="20" aria-hidden="true"><path d="M7 3 3 7h3v8h2V7h3L7 3zm10 18 4-4h-3V9h-2v8h-3l4 4z"/></svg>';
  const cw = ownBindingOf(cwKey), ccw = ownBindingOf(ccwKey);
  btn.disabled = !cw && !ccw;
  btn.addEventListener('click', async () => {
    btn.disabled = true;
    stopRecording();
    try {
      state.config = await backend.setBinding(cwKey, ccw ?? null, state.profile);
      try {
        state.config = await backend.setBinding(ccwKey, cw ?? null, state.profile);
      } catch (e) {
        state.config = await backend.setBinding(cwKey, cw ?? null, state.profile); // put the first one back
        throw e;
      }
      for (const k of [cwKey, ccwKey]) for (const w of ['press', 'longPress']) state.drafts.delete(`${k}|${w}`);
      log(`${describeKey(cwKey).replace(/ 右$/, '')} の右と左を入れ替えました`, 'info');
    } catch (e) {
      toast(`入れ替えられませんでした: ${e}`);
    }
    renderStage();
    renderList();
    renderInspector();
  });
  return btn;
}

/** Editor for one binding key: display name, the press action and (not for knobs) the long press. */
function slotEditor(key, n, isKnob) {
  const profileId = state.profile;
  const saveHere = (binding, clearDraftKey = null) => save(key, binding, profileId, clearDraftKey);
  const own = ownBindingOf(key);
  const inherited = isInherited(key);
  const b = own ?? (inherited ? commonBindingOf(key) : null) ?? {};
  const card = document.createElement('section');
  card.className = 'slot' + (inherited ? ' is-inherited' : '');
  const title = n.dir === 'cw' ? '右に回す' : n.dir === 'ccw' ? '左に回す' : null;
  if (title) {
    const h = document.createElement('div');
    h.className = 'slot-title';
    h.textContent = title;
    card.append(h);
  }
  if (inherited) {
    const note = document.createElement('div');
    note.className = 'inherited-banner';
    note.textContent = '共通プロファイルにて設定あり。変更するとこのアプリ専用の設定が適用されます。';
    card.append(note);
  }

  if (isKnob) {
    card.append(titleField(b.label, v => saveHere({ ...b, label: v })));
  } else {
    // Title with an icon button beside it; the icon shows above the title on the control.
    const row = document.createElement('div');
    row.className = 'title-row';
    row.append(titleField(b.label, v => saveHere({ ...b, label: v })));
    const { button, picker } = iconPicker(b.icon, v => saveHere({ ...b, icon: v }));
    row.append(button);
    card.append(row, picker);
  }

  card.append(actionEditor({
    key, which: 'press',
    title: isKnob ? 'アクション' : 'アクション (タップ)',
    action: b.press,
    allowHold: !isKnob && !b.longPress,
    holdNote: b.longPress ? '長押しを設定しているので、押し続ける設定は使えません' : null,
    inherited,
    onChange: (a, dk) => saveHere({ ...b, press: a ?? undefined }, dk),
  }));

  if (isKnob) {
    card.append(repeatField(b.repeat, v => saveHere({ ...b, repeat: v })));
    const hint = document.createElement('div');
    hint.className = 'repeat-hint';
    hint.textContent = '回数は目安です。アプリによって一部取りこぼすことがあります。';
    card.append(hint);
  }

  if (!isKnob) {
    // Folded at first; open when a long press is set or being set, or the user opened it.
    const fold = document.createElement('details');
    fold.className = 'long-fold';
    fold.open = !!b.longPress || !!b.longLabel || !!b.longIcon || state.drafts.has(`${key}|longPress`) || state.openLong.has(key);
    const summary = document.createElement('summary');
    // Same look as the profile switcher: the name with a down triangle to its right.
    summary.innerHTML = '<span>長押しも割り当てる</span><svg class="caret" viewBox="0 0 24 24" width="20" height="20" aria-hidden="true"><path d="M7 10l5 5 5-5z"/></svg>';
    fold.append(summary);
    fold.addEventListener('toggle', () => {
      if (fold.open) state.openLong.add(key); else state.openLong.delete(key);
    });
    const longDisabled = !!b.press?.hold;
    const longRow = document.createElement('div');
    longRow.className = 'title-row' + (longDisabled ? ' is-disabled' : '');
    const longTitle = titleField(b.longLabel, v => saveHere({ ...b, longLabel: v }));
    const longTitleInput = longTitle.querySelector('input');
    if (longTitleInput) longTitleInput.disabled = longDisabled;
    longRow.append(longTitle);
    const { button: longIconBtn, picker: longIconPicker } = iconPicker(b.longIcon, v => saveHere({ ...b, longIcon: v }));
    longIconBtn.disabled = longDisabled;
    longRow.append(longIconBtn);
    fold.append(longRow, longIconPicker);
    const editor = actionEditor({
      key, which: 'longPress',
      title: null,
      action: b.longPress,
      allowHold: false,
      disabled: longDisabled ? 'タップのアクションが「押し続ける」なので、長押しは使えません' : null,
      inherited,
      onChange: (a, dk) => saveHere({ ...b, longPress: a ?? undefined }, dk),
    });
    fold.append(editor);
    card.append(fold);
  }
  return card;
}

/** Knobs: how many times one detent sends the action (1–10). `onSave` gets undefined for 1. */
function repeatField(value, onSave) {
  const row = document.createElement('label');
  row.className = 'field repeat-field';
  row.innerHTML = '<span class="field-label">1目盛りで</span><input type="number" min="1" max="10" step="1"><span class="repeat-unit">回</span>';
  const input = row.querySelector('input');
  input.value = String(value ?? 1);
  input.addEventListener('change', () => {
    const n = Math.min(10, Math.max(1, Math.round(Number(input.value)) || 1));
    input.value = String(n);
    onSave(n === 1 ? undefined : n);
  });
  input.addEventListener('keydown', e => { if (e.key === 'Enter' && !isImeKey(e)) input.blur(); });
  return row;
}

/** A small inline SVG of a Lucide icon. */
function iconSvg(name, size) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  for (const [k, v] of Object.entries({ width: size, height: size, viewBox: '0 0 24 24', fill: 'none', stroke: 'currentColor', 'stroke-width': 2, 'stroke-linecap': 'round', 'stroke-linejoin': 'round' })) svg.setAttribute(k, String(v));
  svg.innerHTML = ICONS[name];
  return svg;
}

/** The icon button next to the title, and the grid it opens. `onSave` gets a name, or undefined for none. */
function iconPicker(value, onSave) {
  const current = value && Object.hasOwn(ICONS, value) ? value : null;
  const button = document.createElement('button');
  button.type = 'button';
  button.className = 'icon-pick-btn';
  button.title = 'アイコン';
  if (current) button.append(iconSvg(current, 20));
  else { const t = document.createElement('span'); t.className = 'none'; t.textContent = 'なし'; button.append(t); }

  const picker = document.createElement('div');
  picker.className = 'icon-picker';
  picker.hidden = true;
  const none = document.createElement('button');
  none.type = 'button';
  none.className = 'btn-text small-btn icon-picker-none';
  none.textContent = 'アイコンなし';
  none.addEventListener('click', () => onSave(undefined));
  picker.append(none);
  for (const g of ICON_GROUPS) {
    const h = document.createElement('div');
    h.className = 'icon-picker-group';
    h.textContent = g.label;
    const grid = document.createElement('div');
    grid.className = 'icon-picker-grid';
    for (const it of g.items) {
      const b = document.createElement('button');
      b.type = 'button';
      b.title = it.ja;
      if (it.name === current) b.className = 'on';
      b.append(iconSvg(it.name, 18));
      b.addEventListener('click', () => onSave(it.name));
      grid.append(b);
    }
    picker.append(h, grid);
  }
  button.addEventListener('click', () => { picker.hidden = !picker.hidden; });
  return { button, picker };
}

/** A "表示名" text field; `onSave` gets the trimmed text, or undefined when emptied. */
function titleField(value, onSave) {
  const name = document.createElement('label');
  name.className = 'field';
  name.innerHTML = '<span class="field-label">表示名</span><input type="text" maxlength="40">';
  const input = name.querySelector('input');
  input.value = value ?? '';
  input.addEventListener('change', () => onSave(input.value.trim() || undefined));
  input.addEventListener('keydown', e => { if (e.key === 'Enter' && !isImeKey(e)) input.blur(); });
  // Select the whole title on focus so typing replaces it; the first mouseup would undo the selection.
  let keepSelection = false;
  input.addEventListener('focus', () => { input.select(); keepSelection = true; });
  input.addEventListener('mouseup', e => { if (keepSelection) { e.preventDefault(); keepSelection = false; } });
  return name;
}

/** One action slot: type chips (with a clear button once a type is chosen) and the editor of that type. */
function actionEditor({ key, which, title, action, allowHold, holdNote, disabled, inherited = false, onChange }) {
  const wrap = document.createElement('div');
  wrap.className = 'action' + (disabled ? ' is-disabled' : '');
  if (title) {
    const head = document.createElement('div');
    head.className = 'action-head';
    const h = document.createElement('div');
    h.className = 'action-title';
    h.textContent = title;
    head.append(h);
    wrap.append(head);
  }
  if (disabled) {
    const p = document.createElement('p');
    p.className = 'hint-small';
    p.textContent = disabled;
    wrap.append(p);
    return wrap;
  }
  const curProf = profile();
  const isCommon = !curProf || curProf.id === 'common';
  const draftKey = `${key}|${which}`;
  const shown = state.drafts.get(draftKey) ?? action ?? null;
  wrap.append(typeChips(
    shown?.type ?? null,
    type => {
      state.drafts.set(draftKey, blankAction(type));
      renderInspector();
    },
    // Inherited from the common profile: × leaves the common action as it is and goes back to the type
    // choice, so this app can get its own action. Leaving without picking keeps inheriting.
    inherited ? () => {
      stopRecording();
      state.drafts.set(draftKey, { type: null });
      renderInspector();
    } : async () => {
      stopRecording();
      // Only a saved action asks; an unsaved draft is just dropped.
      if (action && prefs.get('confirmClear', true)) {
        const ok = await askConfirm(
          'アクションの消去',
          `${which === 'longPress' ? '長押しの' : 'この'}アクションを消しますか？元に戻せません。`,
          '消す',
          { skippable: true },
        );
        if (!ok) return;
        if ($('#confirm-skip')?.checked) prefs.set('confirmClear', false);
      }
      state.drafts.delete(draftKey);
      if (action) onChange(null);
      else renderInspector();
    },
    { allowMenu: state.isMacos && !isCommon, clearLabel: inherited ? 'このアプリだけ別のアクションにする' : undefined },
  ));
  if (!shown?.type) return wrap;
  wrap.append(actionBody(shown, {
    allowHold, holdNote,
    toast,
    backend,
    isMacos: state.isMacos,
    isCommonProfile: isCommon,
    isInheritedFromCommon: inherited,
    profileApp: isCommon ? null : (curProf.app || curProf.name),
    profileAppLabel: isCommon ? null : curProf.name,
    preferredApp: isCommon ? null : (curProf.app || curProf.name),
    recording: { get: () => state.recording, set: c => { state.recording = c; } },
    onChange: a => onChange(a, draftKey),
    onDraft: a => { state.drafts.set(draftKey, a); renderInspector(); },
  }));
  return wrap;
}

function stopRecording() {
  state.recording?.abort();
  state.recording = null;
  cancelCountdown();
}

async function save(key, binding, targetProfile = state.profile, clearDraftKey = null) {
  const clean = Object.fromEntries(Object.entries(binding).filter(([, v]) => v !== undefined && v !== ''));
  const empty = !clean.label && !clean.icon && !clean.longLabel && !clean.longIcon && !clean.press && !clean.longPress && !(clean.repeat > 1);
  try {
    state.config = await backend.setBinding(key, empty ? null : clean, targetProfile);
    if (clearDraftKey) state.drafts.delete(clearDraftKey);
    renderStage();
    renderList();
    renderInspector();
  } catch (e) {
    toast(String(e));
    renderInspector();
  }
}

// ---------- app-specific profiles (Keyboard Maestro style: running apps list + choose from Applications) ----------

function makeProfileId(appName) {
  const slug = appName.trim().toLowerCase().replace(/[^a-z0-9\u3040-\u30ff\u3400-\u9fff]+/g, '-').replace(/^-+|-+$/g, '') || 'app';
  let id = `app:${slug}`;
  let n = 2;
  while (profiles().some(p => p.id === id)) {
    id = `app:${slug}-${n++}`;
  }
  return id;
}

function findProfileByAppName(appName) {
  const norm = appName.trim().toLowerCase();
  return profiles().find(p => p.id !== 'common' && ((p.app ?? p.name).trim().toLowerCase() === norm || p.name.trim().toLowerCase() === norm));
}

async function addOrSwitchAppProfile(appName, displayLabel = null) {
  const cleanName = (appName ?? '').trim();
  if (!cleanName) return;
  const existing = findProfileByAppName(cleanName);
  if (existing) {
    switchProfile(existing.id);
    return;
  }
  const cleanLabel = (displayLabel ?? '').trim() || cleanName;
  const newProf = {
    id: makeProfileId(cleanName),
    name: cleanLabel.slice(0, 40),
    app: cleanName,
    bindings: {},
  };
  try {
    state.config = await backend.setProfiles([...profiles(), newProf]);
    state.profile = newProf.id;
    state.drafts.clear();
    log(`プロファイル「${newProf.name}」を追加しました`, 'info');
    refresh();
  } catch (e) {
    toast(String(e));
  }
}

function switchProfile(profileId) {
  stopRecording();
  state.profile = profileId;
  state.drafts.clear();
  refresh();
}

let confirmResolve = null;

function closeConfirmModal(accepted) {
  const modal = $('#confirm-modal');
  if (modal) modal.hidden = true;
  const resolve = confirmResolve;
  confirmResolve = null;
  resolve?.(accepted);
}

/** `skippable` shows a "don't ask again" box; read its state from `#confirm-skip` after the promise resolves. */
function askConfirm(title, message, okLabel = '削除する', { skippable = false } = {}) {
  stopRecording();
  const modal = $('#confirm-modal');
  if (!modal) return Promise.resolve(true);
  if (confirmResolve) closeConfirmModal(false);
  const skipRow = $('#confirm-skip-row');
  if (skipRow) skipRow.hidden = !skippable;
  const skip = $('#confirm-skip');
  if (skip) skip.checked = false;
  $('#confirm-title').textContent = title;
  $('#confirm-message').textContent = message;
  $('#confirm-ok').textContent = okLabel;
  modal.hidden = false;
  $('#confirm-cancel')?.focus();
  return new Promise(resolve => {
    confirmResolve = resolve;
  });
}

async function deleteCurrentProfile() {
  if (isCommonProfile()) return;
  const cur = profile();
  if (!cur) return;
  const ok = await askConfirm(
    'プロファイルの削除',
    `プロファイル「${cur.name}」を削除しますか？このアプリ専用の割り当ては元に戻せません。`,
  );
  if (!ok) return;
  const nextList = profiles().filter(p => p.id !== cur.id);
  try {
    state.config = await backend.setProfiles(nextList);
    state.profile = 'common';
    state.drafts.clear();
    log(`プロファイル「${cur.name}」を削除しました`, 'info');
    refresh();
  } catch (e) {
    toast(String(e));
  }
}

async function openAddAppProfileMenu(anchor) {
  let running = [];
  try {
    running = (await backend.runningApps?.()) ?? [];
  } catch {
    running = [];
  }
  for (const app of running) {
    if (app.icon) state.appIcons.set(app.name, app.icon);
  }
  const items = [];
  if (running.length) {
    for (const app of running) {
      const already = !!findProfileByAppName(app.name);
      const displayName = app.label || app.name;
      items.push({
        label: already ? `${displayName} (登録済み)` : displayName,
        icon: app.icon ?? state.appIcons.get(app.name) ?? null,
        checked: already,
        action: () => addOrSwitchAppProfile(app.name, app.label),
      });
    }
  } else {
    items.push({ label: '(起動中のアプリを取得できませんでした)', disabled: true });
  }
  items.push({ divider: true });
  items.push({
    label: 'ほかのアプリを選ぶ…',
    action: async () => {
      try {
        const pickedName = await backend.pickApp?.();
        if (pickedName) await addOrSwitchAppProfile(pickedName);
      } catch (e) {
        toast(String(e));
      }
    },
  });
  // Force open the menu with the running apps list under the profile button.
  $('#menu').hidden = true;
  openMenu(anchor, items);
}

async function openProfileMenu(anchor) {
  await ensureProfileIcons();
  const curProf = profile();
  const items = [
    ...profiles().map(p => ({
      label: p.name,
      icon: iconForProfile(p),
      checked: p.id === state.profile,
      action: () => switchProfile(p.id),
    })),
    { divider: true },
    {
      label: '＋ アプリ別のプロファイルを追加…',
      action: () => openAddAppProfileMenu(anchor),
    },
  ];
  if (!isCommonProfile() && curProf) {
    items.push({
      label: `「${curProf.name}」のプロファイルを削除`,
      action: () => deleteCurrentProfile(),
    });
  }
  items.push(
    { divider: true },
    {
      label: curProf ? `「${curProf.name}」を書き出す…` : 'このプロファイルを書き出す…',
      action: async () => {
        try {
          const path = await backend.exportProfiles?.(state.profile);
          if (path) log(`プロファイル「${curProf?.name ?? state.profile}」を書き出しました (${path})`, 'info');
        } catch (e) {
          toast(String(e));
        }
      },
    },
    {
      label: 'すべてのプロファイルを書き出す…',
      action: async () => {
        try {
          const path = await backend.exportProfiles?.(null);
          if (path) log(`すべてのプロファイルを書き出しました (${path})`, 'info');
        } catch (e) {
          toast(String(e));
        }
      },
    },
    {
      label: 'プロファイルを読み込む…',
      action: async () => {
        try {
          await backend.importProfiles?.();
        } catch (e) {
          toast(String(e));
        }
      },
    },
  );
  openMenu(anchor, items);
}

function permissionCard() {
  const card = document.createElement('div');
  card.className = 'perm';
  card.innerHTML = '<p>キーを送るには、macOS の「アクセシビリティ」で PadKey を許可する必要があります。</p><button class="btn-tonal">システム設定を開く</button>';
  card.querySelector('button').addEventListener('click', () => requestPermission());
  return card;
}

function showPermissionModal(show) {
  const modal = $('#perm-modal');
  if (modal) modal.hidden = !show;
}

function dismissPermissionModal() {
  state.permDismissed = true;
  showPermissionModal(false);
}

function remindPermissionIfNeeded() {
  const modal = $('#perm-modal');
  const res = shouldRemindPermission({
    trusted: state.trusted,
    modalOpen: modal ? !modal.hidden : false,
    dismissed: state.permDismissed,
    reminded: state.permReminded,
  });
  state.permReminded = res.reminded;
  if (res.show) showPermissionModal(true);
}

async function requestPermission() {
  await backend.accessibility(true);
  waitForTrust();
}

let trustTimer = null;
function waitForTrust() {
  if (trustTimer) return;
  trustTimer = setInterval(async () => {
    if (await backend.accessibility(false)) {
      clearInterval(trustTimer);
      trustTimer = null;
      state.trusted = true;
      showPermissionModal(false);
      renderInspector();
      log('アクセシビリティが許可されました。キーを送れます。', 'info');
    }
  }, 1500);
}

function firstControlLabel(layout) {
  const c = layout?.controls?.find(x => !x.inactive && x.kind !== 'knob');
  return c?.label || '最初のボタン';
}

function renderBanner() {
  const b = $('#banner');
  if (state.swapMode) {
    b.hidden = false;
    b.querySelector('.msg').textContent = 'アクション設定の入れ替え中：図のボタンをドラッグして別のボタンに重ねると、アクション設定が入れ替わります。';
    b.querySelector('.act').hidden = true;
    b.querySelector('.cancel').textContent = '完了';
    return;
  }
  b.querySelector('.cancel').textContent = 'やめる';
  if (state.learning) {
    const layout = state.layouts[state.learning];
    b.hidden = false;
    b.querySelector('.msg').textContent = `登録したい ${layout.name} の ${firstControlLabel(layout)} を押してください。`;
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

/** Lights a control on the shown device. */
function flash(instanceId, controlId, dir, on) {
  if (instanceId !== state.shownId) return;
  const targets = document.querySelectorAll(`#board [data-control="${CSS.escape(controlId)}"]`);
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

// ---------- events from the backend ----------

async function onMidi(ev) {
  const m = ev.message;
  if (m.kind !== 'noteOn' && m.kind !== 'noteOff') return;
  const on = m.kind === 'noteOn';

  if (state.learning && on) {
    const layout = state.layouts[state.learning];
    if (isModelPort(layout, ev.portName)) {
      const inst = learnInstance(instances(), layout, m.channel, m.note);
      state.learning = null;
      state.unmatched = null;
      try {
        state.config = await backend.setDevices([...instances(), inst]);
        log(`${inst.name} を登録しました（${firstControlLabel(layout)} = ノート ${m.note}）`, 'info');
      } catch (e) {
        toast(String(e));
      }
      refresh();
      return;
    }
  }

  const hit = matchNote(instances(), state.layouts, state.index, ev.portName, m.channel, m.note);
  if (hit && hit.instance) {
    if (on) jumpTo(hit.instance.id, hit.control.id);
    flash(hit.instance.id, hit.control.id, hit.dir, on);
    return;
  }
  if (hit && hit.unmatchedLayout && on) {
    state.unmatched = { layout: hit.unmatchedLayout, portName: ev.portName, channel: m.channel, note: m.note };
    renderBanner();
  }
  if (on) log(`${ev.portName} ch${m.channel} ノート${m.note}`, 'raw');
}

function describeKey(bindingKey) {
  const [instId, rest] = bindingKey.split('/');
  const inst = instances().find(i => i.id === instId);
  const [controlId, dir] = rest.split(':');
  const c = inst && state.layouts[inst.layout].controls.find(x => x.id === controlId);
  return `${inst?.name ?? instId} ▸ ${c?.label ?? controlId}${dir === 'cw' ? ' 右' : dir === 'ccw' ? ' 左' : ''}`;
}

function bindingForProfile(profileId, key) {
  if (profileId && profileId !== 'common') {
    const p = profiles().find(x => x.id === profileId);
    if (p?.bindings?.[key]) return p.bindings[key];
  }
  return commonProfile()?.bindings?.[key] ?? bindingOf(key);
}

function onFired(ev) {
  remindPermissionIfNeeded();
  const b = bindingForProfile(ev.profile, ev.bindingKey);
  const action = ev.what === 'longPress' ? b?.longPress : b?.press;
  const what = { press: '', longPress: '長押し ', holdStart: '押し続け開始 ', holdEnd: '押し続け終了 ' }[ev.what] ?? '';
  const title = ev.what === 'longPress' ? b?.longLabel : b?.label;
  const name = title ? `${title}（${actionText(action)}）` : actionText(action);
  if (ev.error) {
    log(`${describeKey(ev.bindingKey)}: 送れませんでした — ${ev.error}`, 'error');
    toast(ev.error);
  } else {
    log(`${describeKey(ev.bindingKey)} → ${what}${name}`);
  }
}

// ---------- start ----------

/** Stage 0 kept extra SMC-PADs in the browser storage: move them into the settings file once. */
async function migrateOldDevices() {
  let old = null;
  try { old = JSON.parse(localStorage.getItem(OLD_DEVICES_KEY) ?? 'null'); } catch { old = null; }
  if (!Array.isArray(old)) return;
  const missing = old.filter(o => o.layout && !instances().some(i => i.id === o.id));
  if (missing.length) {
    state.config = await backend.setDevices([...instances(), ...missing.map(({ id, layout, name, shift, channel }) => ({ id, layout, name, shift, channel }))]);
    log(`以前登録した機器 ${missing.length} 台を設定ファイルに移しました`, 'info');
  }
  try { localStorage.removeItem(OLD_DEVICES_KEY); } catch { /* storage may be unavailable */ }
}

async function main() {
  for (const id of LAYOUT_IDS) {
    const res = await fetch(`layouts/${id}.json`);
    if (!res.ok) throw new Error(`layout ${id} could not be loaded (${res.status})`);
    state.layouts[id] = await res.json();
  }
  const view = await backend.getConfig();
  state.config = view.config;
  state.configPath = view.path;
  // Reopen on the profile that was being edited last time (falls back to common if it is gone).
  const lastProfile = prefs.get('profile', 'common');
  if (state.config.profiles?.some(p => p.id === lastProfile)) state.profile = lastProfile;
  // Likewise, show the device that was on screen last time.
  const lastDevice = prefs.get('device', null);
  if (lastDevice && state.config.devices?.some(d => d.id === lastDevice)) {
    state.shownId = lastDevice;
    state.userPicked = true;
  }
  if (view.problem) {
    const msg = `設定ファイルを読めなかったので、空の設定で開きました: ${view.problem}`;
    toast(msg);
    log(msg, 'error');
  }
  await migrateOldDevices();
  state.trusted = await backend.accessibility(false);
  $('#perm-later')?.addEventListener('click', () => dismissPermissionModal());
  $('#perm-allow')?.addEventListener('click', () => requestPermission());
  if (!state.trusted) {
    showPermissionModal(true);
    waitForTrust();
  }

  $('#banner .act').addEventListener('click', () => {
    state.learning = state.unmatched.layout.id;
    state.unmatched = null;
    renderStage();
    renderBanner();
  });
  $('#banner .cancel').addEventListener('click', () => {
    state.swapMode = false;
    state.learning = null;
    state.unmatched = null;
    renderStage();
    renderBanner();
  });
  $('#swap-mode-btn')?.addEventListener('click', () => {
    stopRecording();
    state.swapMode = !state.swapMode;
    renderStage();
    renderBanner();
  });

  // Device "..." menu (rename / delete currently shown device)
  let renamingDeviceId = null;
  const showRenameModal = (inst) => {
    if (inst) stopRecording();
    const modal = $('#rename-modal');
    const input = $('#rename-input');
    if (!modal || !input) return;
    if (!inst) {
      renamingDeviceId = null;
      modal.hidden = true;
      return;
    }
    renamingDeviceId = inst.id;
    input.value = inst.name;
    modal.hidden = false;
    input.focus();
    input.select();
  };
  const submitRename = async () => {
    if (!renamingDeviceId) return;
    const input = $('#rename-input');
    const nextName = input?.value.trim();
    if (!nextName) return;
    const nextList = instances().map(i => (i.id === renamingDeviceId ? { ...i, name: nextName } : i));
    try {
      state.config = await backend.setDevices(nextList);
      log(`機器の名前を「${nextName}」に変更しました`, 'info');
      showRenameModal(null);
      refresh();
    } catch (e) {
      toast(String(e));
    }
  };
  $('#rename-cancel')?.addEventListener('click', () => showRenameModal(null));
  $('#rename-ok')?.addEventListener('click', submitRename);
  $('#rename-input')?.addEventListener('keydown', e => { if (e.key === 'Enter' && !isImeKey(e)) submitRename(); });
  $('#rename-modal')?.addEventListener('click', e => { if (e.target.id === 'rename-modal') showRenameModal(null); });
  $('#confirm-cancel')?.addEventListener('click', () => closeConfirmModal(false));
  $('#confirm-ok')?.addEventListener('click', () => closeConfirmModal(true));
  $('#confirm-modal')?.addEventListener('click', e => { if (e.target.id === 'confirm-modal') closeConfirmModal(false); });

  openDeviceMenuFor = (anchor, inst) => {
    const canDelete = instances().length > 1;
    openMenu(anchor, [
      { label: `「${inst.name}」の名前を変更…`, action: () => showRenameModal(inst) },
      { divider: true },
      {
        label: `「${inst.name}」を削除`,
        disabled: !canDelete,
        action: async () => {
          stopRecording();
          const ok = await askConfirm(
            '機器の削除',
            `機器「${inst.name}」を削除しますか？`,
          );
          if (!ok) return;
          const nextList = instances().filter(i => i.id !== inst.id);
          try {
            state.config = await backend.setDevices(nextList);
            if (state.shownId === inst.id) {
              state.selectedControl = null;
              state.userPicked = false;
            }
            log(`機器「${inst.name}」を削除しました`, 'info');
            refresh();
          } catch (err) {
            toast(String(err));
          }
        },
      },
    ]);
  };

  $('#add-device').addEventListener('click', e => {
    const hasSmc = instances().some(i => i.layout === 'smc-pad-pocket');
    openMenu(e.currentTarget, [
      { label: hasSmc ? 'SMC-PAD Pocket をもう 1 台登録' : 'SMC-PAD Pocket を登録', action: () => { state.learning = 'smc-pad-pocket'; renderStage(); renderBanner(); } },
    ]);
  });
  $('#profile-btn').addEventListener('click', e => { stopRecording(); openProfileMenu(e.currentTarget); });
  // Not the countdowns: "試す" asks the user to bring another app to the front, which blurs this window.
  window.addEventListener('blur', () => { state.recording?.abort(); state.recording = null; });
  document.addEventListener('click', e => { if (!e.target.closest('#menu, [aria-haspopup="menu"]')) closeMenu(); });
  const setLogboxVisible = visible => {
    const lb = $('#logbox');
    if (lb) {
      lb.hidden = !visible;
      if (visible) lb.open = true;
    }
    const cb = $('#settings-show-log');
    if (cb) cb.checked = visible;
    prefs.set('showLog', visible);
  };

  const toggleLogbox = () => {
    const lb = $('#logbox');
    if (!lb) return;
    setLogboxVisible(lb.hidden);
  };

  const syncSettingsModal = async () => {
    const ms = state.config?.longPressMs ?? 300;
    const secInput = $('#long-press-sec');
    if (secInput) secInput.value = String(Number((ms / 1000).toFixed(2)));
    const cbLog = $('#settings-show-log');
    const lb = $('#logbox');
    if (cbLog && lb) cbLog.checked = !lb.hidden;
    const cbClear = $('#settings-confirm-clear');
    if (cbClear) cbClear.checked = !!prefs.get('confirmClear', true);
    try {
      const s = await backend.getAppSettings?.();
      if (s) {
        const cbAuto = $('#settings-autostart');
        if (cbAuto) cbAuto.checked = !!s.autostart;
        const dockRow = $('#settings-dock-row');
        const cbDock = $('#settings-show-dock');
        if (dockRow) dockRow.hidden = !s.isMacos;
        if (cbDock) cbDock.checked = !!s.showInDock;
        const verEl = $('#settings-version');
        if (verEl && s.version) verEl.textContent = `PadKey v${s.version}`;
        const supportRow = $('#settings-support-row');
        const supportUrl = typeof s.supportUrl === 'string' ? s.supportUrl : '';
        if (supportRow) {
          supportRow.hidden = !supportUrl;
          supportRow.dataset.url = supportUrl;
        }
      }
    } catch {
      /* ignore */
    }
  };

  const showSettingsModal = show => {
    if (show) stopRecording();
    const modal = $('#settings-modal');
    if (!modal) return;
    if (show) {
      closeMenu();
      syncSettingsModal();
    }
    modal.hidden = !show;
  };

  $('#settings-btn')?.addEventListener('click', () => showSettingsModal(true));
  $('#settings-close')?.addEventListener('click', () => showSettingsModal(false));
  $('#settings-done')?.addEventListener('click', () => showSettingsModal(false));
  $('#settings-modal')?.addEventListener('click', e => {
    if (e.target.id === 'settings-modal') showSettingsModal(false);
  });

  const saveLongPressMs = async ms => {
    const clamped = Math.min(2000, Math.max(150, Math.round(ms)));
    const secInput = $('#long-press-sec');
    if (secInput) secInput.value = String(Number((clamped / 1000).toFixed(2)));
    try {
      state.config = await backend.setLongPressMs(clamped);
      log(`長押しの判定時間を ${(clamped / 1000).toFixed(2)} 秒に変更しました`, 'info');
    } catch (e) {
      toast(String(e));
      syncSettingsModal();
    }
  };

  $('#long-press-sec')?.addEventListener('change', e => {
    const sec = Number(e.target.value);
    if (!Number.isFinite(sec)) { syncSettingsModal(); return; }
    saveLongPressMs(sec * 1000);
  });
  $('#long-press-reset')?.addEventListener('click', () => saveLongPressMs(300));
  $('#settings-autostart')?.addEventListener('change', async e => {
    try {
      const next = await backend.setAutostart(e.target.checked);
      e.target.checked = !!next;
    } catch (err) {
      toast(String(err));
      syncSettingsModal();
    }
  });
  $('#settings-show-dock')?.addEventListener('change', async e => {
    try {
      state.config = await backend.setShowInDock(e.target.checked);
    } catch (err) {
      toast(String(err));
      syncSettingsModal();
    }
  });
  $('#settings-show-log')?.addEventListener('change', e => setLogboxVisible(e.target.checked));
  $('#settings-confirm-clear')?.addEventListener('change', e => prefs.set('confirmClear', e.target.checked));
  $('#settings-export')?.addEventListener('click', async () => {
    try {
      const path = await backend.exportConfig?.();
      if (path) log(`設定を書き出しました (${path})`, 'info');
    } catch (e) {
      toast(String(e));
    }
  });
  $('#settings-import')?.addEventListener('click', async () => {
    try {
      const next = await backend.importConfig?.();
      if (next) {
        state.config = next;
        syncSettingsModal();
        refresh();
      }
    } catch (e) {
      toast(String(e));
    }
  });
  $('#settings-support')?.addEventListener('click', async () => {
    const url = $('#settings-support-row')?.dataset.url;
    if (!url) return;
    try { await backend.openReleaseUrl(url); } catch (err) { toast(String(err)); }
  });
  $('#settings-check-update')?.addEventListener('click', async e => {
    const btn = e.currentTarget;
    const statusEl = $('#settings-update-status');
    if (!statusEl) return;
    btn.disabled = true;
    statusEl.className = 'settings-update-status';
    statusEl.textContent = '最新のバージョンを確認しています…';
    statusEl.hidden = false;
    try {
      const info = await backend.checkUpdate();
      if (info.hasUpdate && info.latest) {
        statusEl.replaceChildren();
        const msg = document.createElement('span');
        msg.textContent = `新しいバージョン (${info.latest}) が公開されています。`;
        const openBtn = document.createElement('button');
        openBtn.type = 'button';
        openBtn.className = 'btn-text small-btn';
        const isBooth = /^https:\/\/([a-z0-9-]+\.)?booth\.pm\//i.test(info.url ?? '');
        openBtn.textContent = isBooth ? 'BOOTH で開く' : 'ダウンロードページを開く';
        openBtn.addEventListener('click', async () => {
          try { await backend.openReleaseUrl(info.url); } catch (err) { toast(String(err)); }
        });
        statusEl.className = 'settings-update-status has-update';
        statusEl.append(msg, openBtn);
      } else if (!info.latest) {
        statusEl.textContent = `まだ公開されていません (現在 v${info.current})。`;
      } else {
        statusEl.textContent = 'アプリは現在最新版です。';
      }
    } catch (err) {
      statusEl.className = 'settings-update-status error';
      statusEl.textContent = String(err);
    } finally {
      btn.disabled = false;
    }
  });

  document.addEventListener('keydown', e => {
    if (e.key === 'Escape' && !state.recording && !isImeKey(e)) {
      closeMenu();
      const cModal = $('#confirm-modal');
      if (cModal && !cModal.hidden) { closeConfirmModal(false); return; }
      const rModal = $('#rename-modal');
      if (rModal && !rModal.hidden) { showRenameModal(null); return; }
      const sModal = $('#settings-modal');
      if (sModal && !sModal.hidden) { showSettingsModal(false); return; }
      const modal = $('#perm-modal');
      if (modal && !modal.hidden) { dismissPermissionModal(); return; }
      if (state.swapMode) {
        state.swapMode = false;
        renderStage();
        renderBanner();
      }
    }
    if ((e.metaKey || e.ctrlKey) && e.key === ',' && !state.recording) {
      e.preventDefault();
      const sModal = $('#settings-modal');
      showSettingsModal(sModal ? sModal.hidden : true);
    }
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'l' && !state.recording) {
      e.preventDefault();
      toggleLogbox();
    }
  });

  const showLog = new URLSearchParams(location.search).has('log') || !!prefs.get('showLog', false);
  setLogboxVisible(showLog);

  const applyPlatformLabels = isMacos => {
    state.isMacos = isMacos;
    setIsMacos(isMacos);
    const settingsBtn = $('#settings-btn');
    if (settingsBtn) settingsBtn.title = isMacos ? '設定 (⌘,)' : '設定 (Ctrl+,)';
  };
  applyPlatformLabels(isMacosPlatform());
  blockBrowserKeys();
  try {
    const initialSettings = await backend.getAppSettings?.();
    if (initialSettings && typeof initialSettings.isMacos === 'boolean') {
      applyPlatformLabels(initialSettings.isMacos);
    }
  } catch (e) {
    console.warn('getAppSettings failed:', e);
  }

  setupList();
  state.ports = await backend.ports();
  refresh();
  if (!tauri) {
    log('アプリの外で開いているため、MIDI は受け取れません（設定は保存されません）。', 'info');
    return;
  }
  await tauri.event.listen('ports', e => { state.ports = e.payload; refresh(); });
  await tauri.event.listen('midi', e => onMidi(e.payload));
  await tauri.event.listen('fired', e => onFired(e.payload));
  await tauri.event.listen('config-replaced', e => {
    stopRecording();
    state.config = e.payload.config ?? e.payload;
    state.drafts.clear();
    state.openLong.clear();
    state.selectedControl = null;
    refresh();
  });
  await tauri.event.listen('config-io', e => {
    if (e.payload?.log) log(e.payload.log, 'info');
    if (e.payload?.error) toast(String(e.payload.error));
  });
  await tauri.event.listen('toggle-log', () => toggleLogbox());
  // Tray 「設定…」: the flag is taken here too, in case the window was recreated before this listener existed.
  const openSettingsFromTray = async () => {
    let pending = false;
    try {
      pending = await tauri.core.invoke('take_open_settings');
    } catch (e) {
      console.warn('take_open_settings failed:', e);
      return;
    }
    if (!pending) return;
    stopRecording();
    showSettingsModal(true);
  };
  await tauri.event.listen('open-settings', () => { openSettingsFromTray(); });
  await openSettingsFromTray();
  log(`設定ファイル: ${state.configPath}`, 'info');
}

main().catch(e => {
  console.error(e);
  const msg = '起動できませんでした: ' + (e?.message ?? String(e));
  log(msg, 'error');
  toast(msg);
  const logbox = $('#logbox');
  if (logbox) logbox.hidden = false;
});
