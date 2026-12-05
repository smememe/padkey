// node --test tests/menu-action.test.mjs
import { describe, test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import {
  COMMON_MENU_MESSAGE,
  WINDOWS_MENU_MESSAGE,
  actionBody,
  availableActionTypes,
  availableStepTypes,
  cancelCountdown,
  isMenuAllowed,
  normalizeAppId,
  typeChips,
} from '../src/js/actions-ui.js';

class FakeEl {
  constructor(tag) {
    this.tag = tag;
    this.className = '';
    this.attrs = new Map();
    this.children = [];
    this.textContent = '';
    this.innerHTML = '';
    this.hidden = false;
    this.disabled = false;
    this.value = '';
    this.type = '';
    this.title = '';
    this.selected = false;
    this.listeners = new Map();
    this.classList = {
      toggle: (cls, force) => {
        const set = new Set(this.className.split(/\s+/).filter(Boolean));
        if (force) set.add(cls);
        else set.delete(cls);
        this.className = [...set].join(' ');
      },
    };
  }
  setAttribute(k, v) { this.attrs.set(k, String(v)); }
  removeAttribute(k) { this.attrs.delete(k); }
  getAttribute(k) { return this.attrs.get(k) ?? null; }
  append(...nodes) { this.children.push(...nodes); }
  replaceChildren(...nodes) { this.children = [...nodes]; }
  addEventListener(ev, fn) { this.listeners.set(ev, fn); }
  querySelector(sel) {
    const cls = sel.startsWith('.') ? sel.slice(1) : null;
    const found = walk(this, e => (cls ? hasClass(e, cls) : e.tag === sel))[0];
    if (found) return found;
    if (sel === 'input' && this.innerHTML.includes('<input')) return new FakeEl('input');
    return null;
  }
}

function walk(root, pred, out = []) {
  if (pred(root)) out.push(root);
  for (const ch of root.children ?? []) walk(ch, pred, out);
  return out;
}

function hasClass(el, name) {
  return (el.className ?? '').split(/\s+/).includes(name);
}

describe('menu action profile restrictions', () => {
  let hadDocument = false;
  let prevDocument;

  before(() => {
    hadDocument = Object.hasOwn(globalThis, 'document');
    prevDocument = globalThis.document;
    globalThis.document = {
      body: new FakeEl('body'),
      createElement: tag => new FakeEl(tag),
    };
  });

  after(() => {
    if (hadDocument) globalThis.document = prevDocument;
    else delete globalThis.document;
  });

  test('action and macro step type lists hide menu in the common profile and show it in app profiles', () => {
    const commonActions = availableActionTypes({ allowMenu: false }).map(t => t.id);
    const appActions = availableActionTypes({ allowMenu: true }).map(t => t.id);
    assert.ok(!commonActions.includes('menu'));
    assert.ok(appActions.includes('menu'));

    const commonSteps = availableStepTypes({ allowMenu: false }).map(t => t.id);
    const appSteps = availableStepTypes({ allowMenu: true }).map(t => t.id);
    assert.ok(!commonSteps.includes('menu'));
    assert.ok(appSteps.includes('menu'));

    const commonChips = typeChips(null, () => {}, null, { allowMenu: false });
    const appChips = typeChips(null, () => {}, null, { allowMenu: true });
    assert.ok(!walk(commonChips, e => e.tag === 'button').some(b => b.textContent === 'メニュー'));
    assert.ok(walk(appChips, e => e.tag === 'button').some(b => b.textContent === 'メニュー'));
  });

  test('macro step select hides menu option in the common profile and shows it in app profiles', () => {
    const seq = { type: 'sequence', steps: [{ type: 'key', key: 'KeyA', mods: [], hold: false }] };
    const baseCtx = {
      onChange: () => {},
      onDraft: () => {},
      toast: () => {},
      backend: { tryAction: async () => {} },
      recording: { get: () => null, set: () => {} },
    };

    const commonBody = actionBody(seq, { ...baseCtx, isCommonProfile: true });
    const commonOpts = walk(commonBody, e => e.tag === 'option').map(o => o.value);
    assert.ok(!commonOpts.includes('menu'));

    const appBody = actionBody(seq, { ...baseCtx, isCommonProfile: false, profileApp: 'Finder', profileAppLabel: 'Finder' });
    const appOpts = walk(appBody, e => e.tag === 'option').map(o => o.value);
    assert.ok(appOpts.includes('menu'));
  });

  test('app-specific menu editor displays fixed app name without an app selector dropdown', () => {
    const menu = { type: 'menu', path: ['ファイル', '新規'] };
    const body = actionBody(menu, {
      isCommonProfile: false,
      profileApp: 'CLIPStudioPaint',
      profileAppLabel: 'CLIP STUDIO PAINT',
      onChange: () => {},
      onDraft: () => {},
      toast: () => {},
      backend: { runningApps: async () => [], appMenus: async () => [], tryAction: async () => {} },
      recording: { get: () => null, set: () => {} },
    });

    assert.equal(walk(body, e => hasClass(e, 'menu-app-btn')).length, 0);
    assert.equal(walk(body, e => hasClass(e, 'menu-app-list')).length, 0);
    const fixed = walk(body, e => hasClass(e, 'menu-app-fixed'));
    assert.equal(fixed.length, 1);
    const nameEl = walk(fixed[0], e => hasClass(e, 'menu-app-name'))[0];
    assert.equal(nameEl.textContent, 'CLIP STUDIO PAINT');
  });

  test('legacy menu action in the common profile shows guidance text without picker or try button', () => {
    const menu = { type: 'menu', path: ['ファイル', '保存'] };
    const body = actionBody(menu, {
      isCommonProfile: true,
      onChange: () => {},
      onDraft: () => {},
      toast: () => {},
      backend: {},
      recording: { get: () => null, set: () => {} },
    });

    const texts = walk(body, e => e.tag === 'p').map(p => p.textContent);
    assert.ok(texts.includes(COMMON_MENU_MESSAGE));
    assert.equal(walk(body, e => hasClass(e, 'menu-picker')).length, 0);
    assert.equal(walk(body, e => e.tag === 'button' && e.textContent === '試す').length, 0);
  });

  test('Windows hides menu action in both single and macro editors even for app-specific profiles', () => {
    assert.equal(isMenuAllowed({ isCommonProfile: false, isMacos: true }), true);
    assert.equal(isMenuAllowed({ isCommonProfile: true, isMacos: true }), false);
    assert.equal(isMenuAllowed({ isCommonProfile: false, isMacos: false }), false);
    assert.equal(isMenuAllowed({ isCommonProfile: true, isMacos: false }), false);

    const winChips = typeChips(null, () => {}, null, {
      allowMenu: isMenuAllowed({ isCommonProfile: false, isMacos: false }),
    });
    assert.ok(!walk(winChips, e => e.tag === 'button').some(b => b.textContent === 'メニュー'));

    const seq = { type: 'sequence', steps: [{ type: 'key', key: 'KeyA', mods: [], hold: false }] };
    const winSeqBody = actionBody(seq, {
      isCommonProfile: false,
      isMacos: false,
      profileApp: 'Notepad',
      profileAppLabel: 'メモ帳',
      onChange: () => {},
      onDraft: () => {},
      toast: () => {},
      backend: { tryAction: async () => {} },
      recording: { get: () => null, set: () => {} },
    });
    const winOpts = walk(winSeqBody, e => e.tag === 'option').map(o => o.value);
    assert.ok(!winOpts.includes('menu'));

    const winMenuBody = actionBody({ type: 'menu', path: ['ファイル', '保存'] }, {
      isCommonProfile: false,
      isMacos: false,
      profileApp: 'Notepad',
      profileAppLabel: 'メモ帳',
      onChange: () => {},
      onDraft: () => {},
      toast: () => {},
      backend: {},
      recording: { get: () => null, set: () => {} },
    });
    const winTexts = walk(winMenuBody, e => e.tag === 'p').map(p => p.textContent);
    assert.ok(winTexts.includes(WINDOWS_MENU_MESSAGE));
    assert.equal(walk(winMenuBody, e => hasClass(e, 'menu-picker')).length, 0);
    assert.equal(walk(winMenuBody, e => e.tag === 'button' && e.textContent === '試す').length, 0);
  });

  test('disables Try button for menu actions inherited from common profile', () => {
    const baseCtx = {
      isCommonProfile: false,
      isInheritedFromCommon: true,
      isMacos: true,
      profileApp: 'CLIP STUDIO PAINT',
      profileAppLabel: 'CLIP STUDIO PAINT',
      onChange: () => {},
      onDraft: () => {},
      toast: () => {},
      backend: { tryAction: async () => {} },
      recording: { get: () => null, set: () => {} },
    };

    const menuBody = actionBody({ type: 'menu', path: ['ファイル', '保存'] }, baseCtx);
    const menuTry = walk(menuBody, e => e.tag === 'button' && e.textContent === '試す')[0];
    assert.ok(menuTry);
    assert.equal(menuTry.disabled, true);
    assert.equal(menuTry.title, COMMON_MENU_MESSAGE);

    const seqBody = actionBody({
      type: 'sequence',
      steps: [{ type: 'wait', ms: 100 }, { type: 'menu', path: ['ファイル', '保存'] }],
    }, baseCtx);
    const seqTry = walk(seqBody, e => e.tag === 'button' && e.textContent === '試す')[0];
    assert.ok(seqTry);
    assert.equal(seqTry.disabled, true);
    assert.equal(seqTry.title, COMMON_MENU_MESSAGE);

    // Non-menu sequence inherited from common remains enabled.
    const keySeqBody = actionBody({
      type: 'sequence',
      steps: [{ type: 'key', key: 'KeyS', mods: ['cmd'], hold: false }],
    }, baseCtx);
    const keySeqTry = walk(keySeqBody, e => e.tag === 'button' && e.textContent === '試す')[0];
    assert.ok(keySeqTry);
    assert.equal(keySeqTry.disabled, false);
  });

  test('normalizeAppId matches config.rs rules and resolves running app with path or extension', async () => {
    assert.equal(normalizeAppId('/Applications/CLIP STUDIO.app/'), 'clip studio');
    assert.equal(normalizeAppId('C:\\Program Files\\Photoshop.EXE'), 'photoshop');
    assert.equal(normalizeAppId('  Safari.app  '), 'safari');

    let calledPid = null;
    actionBody({ type: 'menu', path: [] }, {
      isCommonProfile: false,
      isMacos: true,
      profileApp: '/Applications/Safari.app',
      profileAppLabel: 'Safari',
      onChange: () => {},
      onDraft: () => {},
      toast: () => {},
      backend: {
        runningApps: async () => [{ pid: 42, name: 'Safari', label: 'Safari', icon: null }],
        appMenus: async pid => {
          calledPid = pid;
          return [{ title: 'ファイル', enabled: true, children: [{ title: '新規', enabled: true, children: [] }] }];
        },
        tryAction: async () => {},
      },
      recording: { get: () => null, set: () => {} },
    });
    await new Promise(r => setTimeout(r, 0));
    assert.equal(calledPid, 42);
  });

  test('aborting shortcut recording does not save or clobber a newer recording', async () => {
    const hadWindow = Object.prototype.hasOwnProperty.call(globalThis, 'window');
    const prevWindow = globalThis.window;
    const winListeners = new Map();
    globalThis.window = {
      addEventListener(type, fn) {
        if (!winListeners.has(type)) winListeners.set(type, new Set());
        winListeners.get(type).add(fn);
      },
      removeEventListener(type, fn) {
        winListeners.get(type)?.delete(fn);
      },
    };
    try {
      let activeRecording = null;
      let onChangeCalls = 0;
      let onDraftCalls = 0;
      const body = actionBody({ type: 'key', key: 'KeyZ', mods: ['cmd'], hold: false }, {
        isCommonProfile: false,
        isMacos: true,
        onChange: () => { onChangeCalls += 1; },
        onDraft: () => { onDraftCalls += 1; },
        toast: () => {},
        backend: { tryAction: async () => {} },
        recording: {
          get: () => activeRecording,
          set: c => { activeRecording = c; },
        },
      });
      const recBtn = walk(body, e => hasClass(e, 'shortcut'))[0];
      assert.ok(recBtn);
      // FakeEl needs classList.add / remove for keyEditor recording toggle.
      recBtn.classList.add = cls => recBtn.classList.toggle(cls, true);
      recBtn.classList.remove = cls => recBtn.classList.toggle(cls, false);

      // Start recording.
      const clickHandler = recBtn.listeners.get('click');
      const run1 = clickHandler();
      assert.ok(activeRecording, 'recording controller should be registered');
      assert.equal(winListeners.get('keydown')?.size, 1);

      // Simulate profile/tab/device change stopping recording and starting another before microtask settles.
      const firstCtrl = activeRecording;
      const newerCtrl = new AbortController();
      firstCtrl.abort();
      activeRecording = newerCtrl;
      await run1;

      assert.equal(onChangeCalls, 0, 'aborting recording must not call onChange/save');
      assert.equal(onDraftCalls, 0, 'aborting recording must not call onDraft');
      assert.equal(activeRecording, newerCtrl, 'aborted recording finally must not clear a newer recording');
      assert.equal(winListeners.get('keydown')?.size ?? 0, 0, 'window keydown listener must be removed on abort');
      assert.equal(winListeners.get('keyup')?.size ?? 0, 0, 'window keyup listener must be removed on abort');
      assert.ok(!hasClass(recBtn, 'recording'), 'recording class must be removed on abort');
    } finally {
      if (hadWindow) globalThis.window = prevWindow;
      else delete globalThis.window;
    }
  });

  test('cancelCountdown aborts Try and mouse position countdowns without firing', async () => {
    let tryCalls = 0;
    let mousePosCalls = 0;
    let changeCalls = 0;
    const baseCtx = {
      isCommonProfile: false,
      isMacos: true,
      onChange: () => { changeCalls += 1; },
      onDraft: () => {},
      toast: () => {},
      backend: {
        tryAction: async () => { tryCalls += 1; },
        mousePosition: async () => { mousePosCalls += 1; return [10, 20]; },
      },
      recording: { get: () => null, set: () => {} },
    };

    const seqBody = actionBody({
      type: 'sequence',
      steps: [{ type: 'key', key: 'KeyS', mods: ['cmd'], hold: false }],
    }, baseCtx);
    const tryBtn = walk(seqBody, e => e.tag === 'button' && e.textContent === '試す')[0];
    assert.ok(tryBtn);
    const tryRun = tryBtn.listeners.get('click')();
    cancelCountdown();
    await tryRun;
    assert.equal(tryCalls, 0, 'cancelled Try countdown must not call tryAction');
    assert.equal(tryBtn.textContent, '試す');

    const mouseBody = actionBody({ type: 'mouse', x: null, y: null, button: 'left', clicks: 1, restore: true }, baseCtx);
    const recBtn = walk(mouseBody, e => e.tag === 'button' && e.textContent === '位置を記録')[0];
    assert.ok(recBtn);
    const recRun = recBtn.listeners.get('click')();
    cancelCountdown();
    await recRun;
    assert.equal(mousePosCalls, 0, 'cancelled mouse position countdown must not query mousePosition');
    assert.equal(changeCalls, 0, 'cancelled mouse position countdown must not save coordinates');
    assert.equal(recBtn.textContent, '位置を記録');
  });
});
