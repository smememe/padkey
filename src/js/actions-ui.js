// Editors for one action: hotkey, menu item, mouse click, text, or a sequence of those with
// waits. Pure DOM; the caller passes what it needs (saving, recording, the backend).

import { MODIFIERS, modifierChipLabel, shortcutText, recordShortcut, isImeKey } from './keys.js';
import {
  TEXT_TOKEN_PRESETS,
  TEXT_TOKEN_PARTS,
  expandTextTemplate,
  hasDateTimeToken,
} from './text-template.js';

export const COMMON_MENU_MESSAGE = 'メニューはアプリ別プロファイルで設定してください';
export const WINDOWS_MENU_MESSAGE = 'Windows ではメニューのアクションは使えません。ショートカットのアクションを使ってください';

export const ACTION_TYPES = [
  { id: 'key', name: 'ショートカット' },
  { id: 'menu', name: 'メニュー' },
  { id: 'mouse', name: 'マウス' },
  { id: 'text', name: 'テキスト' },
  { id: 'open', name: '開く' },
  { id: 'sequence', name: 'マクロ' },
];
const STEP_TYPES = [...ACTION_TYPES.filter(t => t.id !== 'sequence'), { id: 'wait', name: '待つ' }];

/** Normalizes an application name or path to match `config.rs::normalize_app_id`. */
export function normalizeAppId(raw) {
  const trimmed = String(raw ?? '').trim().replace(/[/\\]+$/, '');
  const base = (trimmed.split(/[/\\]/).pop() ?? trimmed).trim();
  const stem = base.replace(/\.(app|exe)$/i, '');
  return stem.trim().toLowerCase();
}

function actionHasMenu(action) {
  if (!action) return false;
  if (action.type === 'menu') return true;
  if (action.type === 'sequence' && Array.isArray(action.steps)) {
    return action.steps.some(s => s?.type === 'menu');
  }
  return false;
}

/** Whether menu actions can be added in the current OS and profile (macOS app-specific profiles only). */
export function isMenuAllowed({ isCommonProfile = false, isMacos = true } = {}) {
  return Boolean(isMacos) && !isCommonProfile;
}

/** Action types selectable in the given profile (menu actions are only for app-specific profiles). */
export function availableActionTypes({ allowMenu = true } = {}) {
  return allowMenu ? ACTION_TYPES : ACTION_TYPES.filter(t => t.id !== 'menu');
}

/** Macro step types selectable in the given profile. */
export function availableStepTypes({ allowMenu = true } = {}) {
  return allowMenu ? STEP_TYPES : STEP_TYPES.filter(t => t.id !== 'menu');
}

/** An empty action of a type (menu / mouse / text are not valid until filled in). */
export function blankAction(type) {
  switch (type) {
    case 'key': return { type: 'key', key: '', mods: [], hold: false };
    case 'menu': return { type: 'menu', path: [] };
    case 'mouse': return { type: 'mouse', x: null, y: null, button: 'left', clicks: 1, restore: true };
    case 'text': return { type: 'text', text: '' };
    case 'open': return { type: 'open', target: '' };
    case 'wait': return { type: 'wait', ms: 300 };
    case 'sequence': return { type: 'sequence', steps: [] };
    default: throw new Error('unknown action type ' + type);
  }
}

/** Whether the action can be saved (the backend checks again). */
export function isComplete(a) {
  if (!a) return false;
  switch (a.type) {
    case 'key': return !!a.key;
    case 'menu': return a.path.length > 0 && a.path.every(p => p.trim());
    case 'mouse': return Number.isFinite(a.x) && Number.isFinite(a.y);
    case 'text': return a.text.length > 0;
    case 'open': return a.target.trim().length > 0;
    case 'wait': return Number.isFinite(a.ms) && a.ms >= 0;
    case 'sequence': return a.steps.length > 0 && a.steps.every(isComplete);
    default: return false;
  }
}

/** Short text for the control on the drawing. */
export function actionText(a) {
  if (!a) return '';
  switch (a.type) {
    case 'key': return shortcutText(a);
    case 'menu': return a.path[a.path.length - 1] ?? '';
    case 'mouse': return a.button === 'right' ? '右クリック' : a.clicks > 1 ? 'ダブルクリック' : 'クリック';
    case 'text': return a.text.replace(/\s+/g, ' ');
    case 'open': return openName(a.target);
    case 'wait': return `${a.ms / 1000} 秒待つ`;
    case 'sequence': return `マクロ ${a.steps.length}`;
    default: return '';
  }
}

/** "TextEdit" for /Applications/TextEdit.app, "memo.txt" for a file path. */
export function openName(target) {
  const last = target.replace(/[\\/]+$/, '').split(/[\\/]/).pop() ?? target;
  return last.replace(/\.app$/i, '');
}

const el = (tag, cls, text) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text != null) e.textContent = text;
  return e;
};

const ICON_CLOSE = '<svg viewBox="0 0 24 24" width="18" height="18"><path d="M6.4 5 12 10.6 17.6 5 19 6.4 13.4 12 19 17.6 17.6 19 12 13.4 6.4 19 5 17.6 10.6 12 5 6.4z"/></svg>';

function iconButton(svg, title, onClick) {
  const b = el('button', 'icon-small');
  b.innerHTML = svg;
  b.title = title;
  b.setAttribute('aria-label', title);
  b.addEventListener('click', onClick);
  return b;
}

let countdownBox = null;
let countdownHideTimer = null;
let countdownBusy = false;
let countdownController = null;
let lastRecordedUntil = 0;

/** Cancels any active 3-second countdown ("試す" or mouse position recording). */
export function cancelCountdown() {
  if (countdownController) {
    countdownController.abort();
    countdownController = null;
    hideCountdown();
  }
}

function sleepAbortable(ms, signal) {
  return new Promise(resolve => {
    if (signal?.aborted) { resolve(); return; }
    const id = setTimeout(() => {
      signal?.removeEventListener('abort', onAbort);
      resolve();
    }, ms);
    const onAbort = () => {
      clearTimeout(id);
      resolve();
    };
    signal?.addEventListener('abort', onAbort, { once: true });
  });
}

function showCountdown(numText, subText) {
  clearTimeout(countdownHideTimer);
  if (!countdownBox) {
    countdownBox = el('div', 'countdown-badge');
    countdownBox.setAttribute('aria-live', 'polite');
    countdownBox.append(el('div', 'countdown-num'), el('div', 'countdown-sub'));
    document.body.append(countdownBox);
  }
  const numEl = countdownBox.querySelector('.countdown-num');
  const subEl = countdownBox.querySelector('.countdown-sub');
  numEl.textContent = numText;
  numEl.classList.toggle('done', String(numText).length > 2);
  subEl.textContent = subText ?? '';
  countdownBox.hidden = false;
}

function finishCountdown(doneText, subText, holdMs = 750) {
  showCountdown(doneText, subText);
  countdownHideTimer = setTimeout(() => {
    if (countdownBox) countdownBox.hidden = true;
  }, holdMs);
}

function hideCountdown() {
  clearTimeout(countdownHideTimer);
  if (countdownBox) countdownBox.hidden = true;
}

/**
 * ctx: {
 *   onChange(action|null)   save (only called with complete actions or null),
 *   onDraft(action)         keep an incomplete action on screen,
 *   allowHold, holdNote, toast(msg), backend {mousePosition(), tryAction(a, delay)},
 *   recording: {get(), set(ctrl|null)}
 * }
 */
export function actionBody(action, ctx, { inSequence = false } = {}) {
  const box = el('div', 'action-body');
  const commit = a => (isComplete(a) ? ctx.onChange(a) : ctx.onDraft(a));

  if (action.type === 'key') box.append(...keyEditor(action, commit, ctx, inSequence));
  if (action.type === 'menu') box.append(...menuEditor(action, commit, ctx, inSequence));
  if (action.type === 'mouse') box.append(...mouseEditor(action, commit, ctx, inSequence));
  if (action.type === 'text') box.append(...textEditor(action, commit, ctx, inSequence));
  if (action.type === 'open') box.append(...openEditor(action, commit, ctx, inSequence));
  if (action.type === 'wait') box.append(...waitEditor(action, commit));
  if (action.type === 'sequence') box.append(...sequenceEditor(action, commit, ctx));
  return box;
}

function keyEditor(action, commit, ctx, inSequence) {
  const out = [];
  const row = el('div', 'action-row');
  const has = !!action.key;
  const rec = el('button', 'shortcut' + (has ? '' : ' empty'), has ? shortcutText(action) : 'クリックしてキーを押す');
  rec.title = 'クリックしてから、割り当てたいキーを押します（修飾キーだけでも可）';
  const resetRecLabel = () => {
    rec.classList.remove('recording');
    rec.textContent = has ? shortcutText(action) : 'クリックしてキーを押す';
  };
  rec.addEventListener('click', async () => {
    if (ctx.recording.get()) { ctx.recording.get().abort(); return; }
    const ctrl = new AbortController();
    ctx.recording.set(ctrl);
    rec.classList.add('recording');
    rec.textContent = 'キーを押してください…';
    try {
      const got = await recordShortcut(ctrl.signal);
      if (ctrl.signal.aborted || !got) {
        resetRecLabel();
        return;
      }
      commit({ ...action, key: got.key, mods: got.mods });
    } catch (e) {
      resetRecLabel();
      if (!ctrl.signal.aborted) ctx.toast(e.message);
    } finally {
      if (ctx.recording.get() === ctrl) ctx.recording.set(null);
    }
  });
  row.append(rec);
  out.push(row);
  if (has) {
    const chips = el('div', 'chips');
    for (const m of MODIFIERS) {
      const on = action.mods?.includes(m.id);
      const chip = el('button', 'chip-filter' + (on ? ' on' : ''), modifierChipLabel(m));
      chip.addEventListener('click', () => {
        const mods = on ? action.mods.filter(x => x !== m.id) : [...(action.mods ?? []), m.id];
        commit({ ...action, mods });
      });
      chips.append(chip);
    }
    out.push(chips);
  }
  if (has && !inSequence && ctx.allowHold) {
    const hold = el('label', 'check');
    hold.innerHTML = '<input type="checkbox"><span>押している間ずっと押し続ける</span>';
    const cb = hold.querySelector('input');
    cb.checked = !!action.hold;
    cb.addEventListener('change', () => commit({ ...action, hold: cb.checked }));
    out.push(hold);
  } else if (has && !inSequence && ctx.holdNote) {
    out.push(el('p', 'hint-small', ctx.holdNote));
  }
  return out;
}

function tryButton(action, ctx) {
  const immediate = action.type === 'menu';
  const inheritedCommonMenu = Boolean(ctx.isInheritedFromCommon) && actionHasMenu(action);
  const b = el('button', 'btn-text small-btn', '試す');
  b.title = inheritedCommonMenu
    ? COMMON_MENU_MESSAGE
    : immediate
      ? '対象アプリを前面に出して、このメニューを一度だけ実行します'
      : '3 秒後に一度だけ実行します。その間に試したいアプリを前に出してください';
  b.disabled = !isComplete(action) || inheritedCommonMenu;
  const tryOpts = {
    isCommon: Boolean(ctx.isCommonProfile || ctx.isInheritedFromCommon),
    profileApp: ctx.profileApp ?? null,
  };
  b.addEventListener('click', async () => {
    if (countdownBusy || inheritedCommonMenu) return;
    const ctrl = new AbortController();
    countdownController = ctrl;
    countdownBusy = true;
    b.disabled = true;
    try {
      if (!immediate) {
        for (let n = 3; n > 0; n--) {
          b.textContent = `${n}…`;
          showCountdown(String(n), 'アクションを実行します');
          await sleepAbortable(1000, ctrl.signal);
          if (ctrl.signal.aborted) return;
        }
        b.textContent = '試す';
        if (countdownController === ctrl) countdownController = null;
        finishCountdown('実行', actionText(action), 600);
      } else if (countdownController === ctrl) {
        countdownController = null;
      }
      await ctx.backend.tryAction(action, 0, tryOpts);
    } catch (e) {
      if (!ctrl.signal.aborted) ctx.toast(String(e));
    } finally {
      if (countdownController === ctrl) countdownController = null;
      b.textContent = '試す';
      b.disabled = !isComplete(action) || inheritedCommonMenu;
      countdownBusy = false;
    }
  });
  return b;
}

function menuEditor(action, commit, ctx, inSequence) {
  if (ctx.isMacos === false || ctx.isCommonProfile) {
    const msg = ctx.isMacos === false ? WINDOWS_MENU_MESSAGE : COMMON_MENU_MESSAGE;
    const out = [el('p', 'menu-picker-status error', msg)];
    if (action.path.length > 0) {
      out.push(el('p', 'hint-small', `設定済み: ${action.path.join(' ▸ ')}`));
    }
    return out;
  }

  const hasPath = action.path.length > 0;
  const startOpen = !hasPath;
  const targetAppKey = (ctx.profileApp ?? ctx.preferredApp ?? '').trim();
  const targetAppDisplay = (ctx.profileAppLabel ?? ctx.profileApp ?? ctx.preferredApp ?? '').trim();

  const summaryRow = el('div', 'action-row menu-picked-row');
  const chosenLabel = el(
    'span',
    'menu-picked' + (hasPath ? '' : ' empty'),
    hasPath ? action.path.join(' ▸ ') : 'メニュー項目を選んでください',
  );
  if (hasPath) chosenLabel.title = action.path.join(' > ');
  const pickBtn = el('button', 'btn-tonal small-btn', startOpen ? '閉じる' : '変更…');
  pickBtn.type = 'button';
  summaryRow.append(chosenLabel, pickBtn);

  const picker = el('div', 'menu-picker');
  picker.hidden = !startOpen;

  let currentTree = [];
  let loadSeq = 0;

  const topRow = el('div', 'menu-picker-bar');
  const appFixed = el('div', 'menu-app-fixed');
  const appIconEl = el('img', 'app-icon');
  appIconEl.alt = '';
  appIconEl.hidden = true;
  const appNameEl = el('span', 'menu-app-name', targetAppDisplay || '(対象アプリなし)');
  appFixed.append(appIconEl, appNameEl);

  const reloadBtn = iconButton(
    '<svg viewBox="0 0 24 24" width="18" height="18"><path d="M17.65 6.35A7.95 7.95 0 0 0 12 4a8 8 0 1 0 7.73 10h-2.08A6 6 0 1 1 12 6c1.66 0 3.14.69 4.22 1.78L13 11h7V4l-2.35 2.35z"/></svg>',
    'メニューを再読み込み',
    () => loadTargetAppMenus(),
  );
  reloadBtn.type = 'button';
  topRow.append(appFixed, reloadBtn);

  function setFixedAppIcon(iconUrl) {
    if (iconUrl) {
      appIconEl.src = iconUrl;
      appIconEl.hidden = false;
    } else {
      appIconEl.removeAttribute('src');
      appIconEl.hidden = true;
    }
  }

  const searchInput = el('input', 'text-input menu-search');
  searchInput.type = 'search';
  searchInput.placeholder = 'メニュー項目を検索…';
  searchInput.setAttribute('aria-label', 'メニュー項目を検索');

  const statusBox = el('div', 'menu-picker-status');
  statusBox.hidden = true;
  const treeBox = el('div', 'menu-tree');

  picker.append(topRow, searchInput, statusBox, treeBox);

  function setStatus(text, isError = false) {
    statusBox.textContent = text;
    statusBox.classList.toggle('error', isError);
    statusBox.hidden = !text;
  }

  function selectPath(path) {
    picker.hidden = true;
    pickBtn.textContent = '変更…';
    commit({ ...action, path });
  }

  function renderTree() {
    treeBox.replaceChildren();
    if (!currentTree.length) return;
    const q = searchInput.value.trim().toLowerCase();
    const currentJoined = action.path.join(' > ');

    if (q) {
      const flat = [];
      const walk = (nodes, prefix, enabledSoFar) => {
        for (const n of nodes) {
          const path = [...prefix, n.title];
          const en = enabledSoFar && n.enabled !== false;
          if (n.children && n.children.length > 0) {
            walk(n.children, path, en);
          } else if (path.some(seg => seg.toLowerCase().includes(q))) {
            flat.push({ path, enabled: en });
          }
        }
      };
      walk(currentTree, [], true);
      if (!flat.length) {
        treeBox.append(el('p', 'menu-empty', '一致するメニュー項目がありません'));
        return;
      }
      for (const item of flat) {
        const joined = item.path.join(' > ');
        const btn = el(
          'button',
          'menu-leaf' + (!item.enabled ? ' is-disabled' : '') + (joined === currentJoined ? ' current' : ''),
          item.path.join(' ▸ '),
        );
        btn.type = 'button';
        if (!item.enabled) btn.title = '今は無効 (灰色) ですが、選んで割り当てられます';
        btn.addEventListener('click', () => selectPath(item.path));
        treeBox.append(btn);
      }
      return;
    }

    const buildNode = (node, prefix, enabledSoFar) => {
      const path = [...prefix, node.title];
      const en = enabledSoFar && node.enabled !== false;
      if (node.children && node.children.length > 0) {
        const det = el('details', 'menu-branch' + (!en ? ' is-disabled' : ''));
        if (action.path.length > prefix.length && action.path[prefix.length] === node.title) {
          det.open = true;
        }
        const sum = el('summary', 'menu-branch-title', node.title);
        det.append(sum);
        const list = el('div', 'menu-branch-children');
        for (const child of node.children) {
          list.append(buildNode(child, path, en));
        }
        det.append(list);
        return det;
      }
      const joined = path.join(' > ');
      const btn = el(
        'button',
        'menu-leaf' + (!en ? ' is-disabled' : '') + (joined === currentJoined ? ' current' : ''),
        node.title,
      );
      btn.type = 'button';
      if (!en) btn.title = '今は無効 (灰色) ですが、選んで割り当てられます';
      btn.addEventListener('click', () => selectPath(path));
      return btn;
    };

    for (const root of currentTree) {
      treeBox.append(buildNode(root, [], true));
    }
  }

  async function loadTargetAppMenus() {
    const seq = ++loadSeq;
    reloadBtn.disabled = true;
    currentTree = [];
    treeBox.replaceChildren();
    if (!targetAppKey) {
      setStatus('対象アプリが見つかりません', true);
      reloadBtn.disabled = false;
      return;
    }
    setStatus('メニューを読み込んでいます…');
    try {
      if (!ctx.backend?.runningApps) {
        throw new Error('この環境ではメニューの一覧取得に対応していません');
      }
      const apps = await ctx.backend.runningApps();
      if (seq !== loadSeq) return;
      const list = Array.isArray(apps) ? apps : [];
      const targetNorm = normalizeAppId(targetAppKey);
      const targetApp = list.find(a => normalizeAppId(a.name) === targetNorm) ?? null;
      if (!targetApp) {
        if (ctx.backend?.appIcon) {
          const fallbackIcon = await ctx.backend.appIcon(targetAppKey).catch(() => null);
          if (seq === loadSeq) setFixedAppIcon(fallbackIcon);
        }
        setStatus(`${targetAppDisplay || targetAppKey} を起動してから再読み込みしてください`);
        return;
      }
      appNameEl.textContent = targetApp.label || targetAppDisplay || targetApp.name;
      setFixedAppIcon(targetApp.icon);
      const tree = await ctx.backend.appMenus(Number(targetApp.pid));
      if (seq !== loadSeq) return;
      currentTree = Array.isArray(tree) ? tree : [];
      setStatus('');
      renderTree();
    } catch (e) {
      if (seq !== loadSeq) return;
      setStatus(String(e), true);
    } finally {
      if (seq === loadSeq) reloadBtn.disabled = false;
    }
  }

  searchInput.addEventListener('input', () => renderTree());

  pickBtn.addEventListener('click', () => {
    const opening = picker.hidden;
    picker.hidden = !opening;
    pickBtn.textContent = opening ? '閉じる' : (hasPath ? '変更…' : '選ぶ…');
    if (opening) loadTargetAppMenus();
  });

  if (startOpen) {
    loadTargetAppMenus();
  }

  const out = [
    summaryRow,
    picker,
    el('p', 'hint-small', 'このプロファイルのアプリのメニューから実行する項目を選びます。'),
  ];
  if (!inSequence) out.push(tryButton(action, ctx));
  return out;
}

function mouseEditor(action, commit, ctx, inSequence) {
  const out = [];
  const pos = el('div', 'action-row');
  const hasPos = Number.isFinite(action.x) && Number.isFinite(action.y);
  const justRecorded = hasPos && Date.now() < lastRecordedUntil;
  const where = el(
    'span',
    'mouse-pos' + (justRecorded ? ' just-recorded' : ''),
    hasPos ? `x ${Math.round(action.x)} / y ${Math.round(action.y)}` : '位置が未設定',
  );
  if (justRecorded) {
    setTimeout(() => where.classList.remove('just-recorded'), Math.max(0, lastRecordedUntil - Date.now()));
  }
  const rec = el('button', 'btn-tonal small-btn', '位置を記録');
  rec.title = '押してから 3 秒以内に、クリックしたい場所へマウスを動かしてください';
  rec.addEventListener('click', async () => {
    if (countdownBusy) return;
    const ctrl = new AbortController();
    countdownController = ctrl;
    countdownBusy = true;
    rec.disabled = true;
    try {
      for (let n = 3; n > 0; n--) {
        rec.textContent = `${n} 秒後に記録…`;
        showCountdown(String(n), 'マウスの位置を記録します');
        await sleepAbortable(1000, ctrl.signal);
        if (ctrl.signal.aborted) return;
      }
      const [x, y] = await ctx.backend.mousePosition();
      if (ctrl.signal.aborted) return;
      if (countdownController === ctrl) countdownController = null;
      const coordText = `x ${Math.round(x)} / y ${Math.round(y)}`;
      lastRecordedUntil = Date.now() + 1400;
      finishCountdown(coordText, '記録しました', 900);
      commit({ ...action, x, y });
    } catch (e) {
      if (!ctrl.signal.aborted) {
        hideCountdown();
        ctx.toast(String(e));
      }
    } finally {
      if (countdownController === ctrl) countdownController = null;
      rec.disabled = false;
      rec.textContent = '位置を記録';
      countdownBusy = false;
    }
  });
  pos.append(where, rec);
  out.push(pos);

  const opts = el('div', 'chips');
  for (const [id, name] of [['left', '左クリック'], ['right', '右クリック']]) {
    const c = el('button', 'chip-filter' + (action.button === id ? ' on' : ''), name);
    c.addEventListener('click', () => commit({ ...action, button: id }));
    opts.append(c);
  }
  for (const n of [1, 2]) {
    const c = el('button', 'chip-filter' + (action.clicks === n ? ' on' : ''), n === 1 ? '1 回' : '2 回');
    c.addEventListener('click', () => commit({ ...action, clicks: n }));
    opts.append(c);
  }
  out.push(opts);
  const back = el('label', 'check');
  back.innerHTML = '<input type="checkbox"><span>クリックしたあと、マウスを元の位置に戻す</span>';
  const cb = back.querySelector('input');
  cb.checked = !!action.restore;
  cb.addEventListener('change', () => commit({ ...action, restore: cb.checked }));
  out.push(back);
  if (!inSequence) out.push(tryButton(action, ctx));
  return out;
}

function textEditor(action, commit, ctx, inSequence) {
  const area = el('textarea', 'text-input');
  area.rows = 3;
  area.value = action.text;
  area.setAttribute('aria-label', '入力するテキスト');

  const preview = el('p', 'text-preview');
  const updatePreview = () => {
    const val = area.value;
    if (hasDateTimeToken(val)) {
      preview.hidden = false;
      preview.textContent = `入力イメージ: ${expandTextTemplate(val)}`;
    } else {
      preview.hidden = true;
      preview.textContent = '';
    }
  };
  updatePreview();

  area.addEventListener('input', updatePreview);
  area.addEventListener('change', () => commit({ ...action, text: area.value }));

  const insertWrap = el('div', 'text-insert-wrap');
  const toggleBtn = el('button', 'btn-tonal small-btn text-insert-btn', '+日時入力 ▾');
  toggleBtn.type = 'button';
  toggleBtn.setAttribute('aria-expanded', 'false');

  const menu = el('div', 'text-token-menu');
  menu.hidden = true;

  const insertToken = token => {
    const start = area.selectionStart ?? area.value.length;
    const end = area.selectionEnd ?? area.value.length;
    const next = area.value.slice(0, start) + token + area.value.slice(end);
    area.value = next;
    menu.hidden = true;
    toggleBtn.setAttribute('aria-expanded', 'false');
    updatePreview();
    commit({ ...action, text: next });
  };

  const exampleSpans = [];
  TEXT_TOKEN_PRESETS.forEach(item => {
    const opt = el('button', 'text-token-option');
    opt.type = 'button';
    opt.title = item.token;
    const label = el('span', 'text-token-label', item.label);
    const example = el('span', 'text-token-example', '');
    exampleSpans.push([example, item.token]);
    opt.append(label, example);
    opt.addEventListener('click', () => insertToken(item.token));
    menu.append(opt);
  });

  const partsRow = el('div', 'text-token-parts');
  for (const part of TEXT_TOKEN_PARTS) {
    const btn = el('button', 'text-token-part', part.label);
    btn.type = 'button';
    btn.title = part.token;
    btn.addEventListener('click', () => insertToken(part.token));
    partsRow.append(btn);
  }
  menu.append(partsRow);

  const closeMenu = () => {
    if (menu.hidden) return;
    menu.hidden = true;
    toggleBtn.setAttribute('aria-expanded', 'false');
  };

  toggleBtn.addEventListener('click', e => {
    e.stopPropagation();
    const opening = menu.hidden;
    if (opening) {
      const now = new Date();
      for (const [span, token] of exampleSpans) {
        span.textContent = expandTextTemplate(token, now);
      }
      menu.hidden = false;
      toggleBtn.setAttribute('aria-expanded', 'true');
      const onDocClick = ev => {
        if (!menu.isConnected || !insertWrap.contains(ev.target)) {
          closeMenu();
          document.removeEventListener('click', onDocClick);
        }
      };
      document.addEventListener('click', onDocClick);
    } else {
      closeMenu();
    }
  });

  const hintRow = el('div', 'text-hint-row');
  hintRow.append(el('p', 'hint-small', '文字列を入力'), toggleBtn);
  insertWrap.append(hintRow, menu);

  return [area, insertWrap, preview];
}

function openEditor(action, commit, ctx, inSequence) {
  const row = el('div', 'action-row');
  const name = el('span', 'open-name' + (action.target ? '' : ' empty'), action.target ? openName(action.target) : '未選択');
  name.title = action.target;
  const pick = el('button', 'btn-tonal small-btn', '選ぶ…');
  pick.addEventListener('click', async () => {
    try {
      const path = await ctx.backend.pickPath();
      if (path) commit({ ...action, target: path });
    } catch (e) {
      ctx.toast(String(e));
    }
  });
  row.append(name, pick);
  const input = el('input', 'text-input path');
  input.type = 'text';
  input.value = action.target;
  input.setAttribute('aria-label', '開くアプリかファイルの場所');
  input.addEventListener('change', () => commit({ ...action, target: input.value.trim() }));
  input.addEventListener('keydown', e => { if (e.key === 'Enter' && !isImeKey(e)) input.blur(); });
  const out = [row, input, el('p', 'hint-small', '指定したアプリケーション・ファイル・フォルダを開きます。')];
  return out;
}

function waitEditor(action, commit) {
  const row = el('div', 'action-row');
  const input = el('input', 'text-input num');
  input.type = 'number';
  input.min = '0';
  input.max = '10';
  input.step = '0.1';
  input.value = String(action.ms / 1000);
  // Commit on blur / Enter rather than 'change': WebKit fires 'change' on every arrow-key or spinner step,
  // and the commit re-renders the editor, which would drop focus after one step.
  // Enter commits and re-renders; the blur that follows must not commit the same value again.
  let committedMs = action.ms;
  const save = () => {
    const sec = Math.min(10, Math.max(0, Number(input.value) || 0));
    const ms = Math.round(sec * 1000);
    input.value = String(ms / 1000); // show the clamped value even when nothing changes (e.g. 99 -> 10)
    if (ms === committedMs) return;
    committedMs = ms;
    commit({ ...action, ms });
  };
  input.addEventListener('blur', save);
  input.addEventListener('keydown', e => { if (e.key === 'Enter' && !e.isComposing) save(); });
  row.append(input, el('span', 'unit', '秒'));
  return [row];
}

function sequenceEditor(action, commit, ctx) {
  const out = [];
  const list = el('ol', 'steps');
  const steps = action.steps;
  const setStep = (i, step) => {
    const next = [...steps];
    next[i] = step;
    commit({ ...action, steps: next });
  };
  const stepTypes = availableStepTypes({
    allowMenu: isMenuAllowed({ isCommonProfile: !!ctx.isCommonProfile, isMacos: ctx.isMacos !== false }),
  });
  steps.forEach((step, i) => {
    const li = el('li', 'step');
    const head = el('div', 'step-head');
    const sel = el('select', 'step-type');
    const options = step.type === 'menu' && !stepTypes.some(t => t.id === 'menu')
      ? [...stepTypes, { id: 'menu', name: 'メニュー' }]
      : stepTypes;
    for (const t of options) {
      const o = el('option', null, t.name);
      o.value = t.id;
      o.selected = t.id === step.type;
      sel.append(o);
    }
    sel.addEventListener('change', () => setStep(i, blankAction(sel.value)));
    head.append(el('span', 'step-no', `アクション ${i + 1}`), el('span', 'spacer'));
    const move = (d) => {
      const next = [...steps];
      [next[i], next[i + d]] = [next[i + d], next[i]];
      commit({ ...action, steps: next });
    };
    const up = iconButton('<svg viewBox="0 0 24 24" width="18" height="18"><path d="M7 14l5-5 5 5z"/></svg>', '上へ', () => move(-1));
    up.disabled = i === 0;
    const down = iconButton('<svg viewBox="0 0 24 24" width="18" height="18"><path d="M7 10l5 5 5-5z"/></svg>', '下へ', () => move(1));
    down.disabled = i === steps.length - 1;
    const del = iconButton(ICON_CLOSE, 'このアクションを消す', () => commit({ ...action, steps: steps.filter((_, j) => j !== i) }));
    head.append(up, down, del);
    li.append(head, sel);
    li.append(actionBody(step, {
      ...ctx,
      allowHold: false,
      holdNote: null,
      onChange: a => setStep(i, a),
      onDraft: a => setStep(i, a),
    }, { inSequence: true }));
    list.append(li);
  });
  out.push(list);
  const add = el('button', 'btn-text small-btn', '＋ アクションを追加');
  add.addEventListener('click', () => commit({ ...action, steps: [...steps, blankAction('key')] }));
  out.push(add);
  out.push(tryButton(action, ctx));
  return out;
}

/**
 * Type chips (ショートカット / メニュー / …) above the editor.
 * When `current` is chosen, shows only that type chip with a clear (×) button next to it;
 * when nothing is chosen yet, shows all 6 type buttons.
 */
export function typeChips(current, onPick, onClear, { allowMenu = true, clearLabel = 'このアクションを消す' } = {}) {
  const row = el('div', 'chips type-chips' + (current ? ' picked' : ''));
  if (current) {
    const t = ACTION_TYPES.find(x => x.id === current) ?? { id: current, name: current };
    const chip = el('span', 'chip-filter on', t.name);
    row.append(chip);
    if (onClear) {
      row.append(iconButton(ICON_CLOSE, clearLabel, onClear));
    }
    return row;
  }
  for (const t of availableActionTypes({ allowMenu })) {
    const c = el('button', 'chip-filter', t.name);
    c.addEventListener('click', () => onPick(t.id));
    row.append(c);
  }
  return row;
}
