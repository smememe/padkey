// Key names (KeyboardEvent.code) PadKey can send, and how shortcuts are written on screen.
// The set must match src-tauri/src/keymap.rs (tests/keys.test.mjs checks it).

const LETTERS = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ'.split('').map(c => ['Key' + c, c]);
const DIGITS = '0123456789'.split('').map(d => ['Digit' + d, d]);
const FKEYS = Array.from({ length: 20 }, (_, i) => ['F' + (i + 1), 'F' + (i + 1)]);
const NUMPAD = '0123456789'.split('').map(d => ['Numpad' + d, 'テンキー' + d]);

/** code -> label shown on screen */
export const KEY_LABELS = Object.freeze(Object.fromEntries([
  ...LETTERS, ...DIGITS, ...FKEYS, ...NUMPAD,
  ['Space', 'Space'], ['Enter', '↩'], ['Tab', '⇥'], ['Escape', 'esc'], ['Backspace', '⌫'], ['Delete', '⌦'],
  ['ArrowLeft', '←'], ['ArrowRight', '→'], ['ArrowUp', '↑'], ['ArrowDown', '↓'],
  ['Home', 'Home'], ['End', 'End'], ['PageUp', 'PgUp'], ['PageDown', 'PgDn'],
  ['Minus', '-'], ['Equal', '='], ['BracketLeft', '['], ['BracketRight', ']'], ['Backslash', '\\'],
  ['Semicolon', ';'], ['Quote', "'"], ['Backquote', '`'], ['Comma', ','], ['Period', '.'], ['Slash', '/'],
  ['IntlYen', '¥'], ['IntlRo', 'ろ'], ['Lang1', 'かな'], ['Lang2', '英数'],
  ['NumpadAdd', 'テンキー+'], ['NumpadSubtract', 'テンキー-'], ['NumpadMultiply', 'テンキー*'],
  ['NumpadDivide', 'テンキー/'], ['NumpadDecimal', 'テンキー.'], ['NumpadEnter', 'テンキー↩'], ['NumpadEqual', 'テンキー='],
  ['ShiftLeft', '⇧'], ['ControlLeft', '⌃'], ['AltLeft', '⌥'], ['MetaLeft', '⌘'],
]));

export const MODIFIERS = Object.freeze([
  { id: 'ctrl', symbol: '⌃', name: 'control' },
  { id: 'alt', symbol: '⌥', name: 'option' },
  { id: 'shift', symbol: '⇧', name: 'shift' },
  { id: 'cmd', symbol: '⌘', name: 'command' },
]);

/** Right-hand modifier keys are stored as the left ones. */
const MODIFIER_CODES = {
  ShiftLeft: 'ShiftLeft', ShiftRight: 'ShiftLeft', ControlLeft: 'ControlLeft', ControlRight: 'ControlLeft',
  AltLeft: 'AltLeft', AltRight: 'AltLeft', MetaLeft: 'MetaLeft', MetaRight: 'MetaLeft',
};
const MODIFIER_OF_KEY = { ShiftLeft: 'shift', ControlLeft: 'ctrl', AltLeft: 'alt', MetaLeft: 'cmd' };

export function isKnownKey(code) {
  return Object.hasOwn(KEY_LABELS, code);
}

/** "⌘⇧Z" style text (modifiers in the macOS order ⌃⌥⇧⌘). */
export function shortcutText(action) {
  if (!action) return '';
  const mods = MODIFIERS.filter(m => action.mods?.includes(m.id) && MODIFIER_OF_KEY[action.key] !== m.id)
    .map(m => m.symbol).join('');
  return mods + (KEY_LABELS[action.key] ?? action.key);
}

function modsOf(e) {
  return MODIFIERS.filter(m => ({ ctrl: e.ctrlKey, alt: e.altKey, shift: e.shiftKey, cmd: e.metaKey })[m.id]).map(m => m.id);
}

/**
 * Records one shortcut from the keyboard. A modifier pressed and released alone records that
 * modifier on its own. Resolves with {key, mods} or null when cancelled.
 */
export function recordShortcut(signal) {
  return new Promise((resolve, reject) => {
    let lastModifier = null;
    const done = v => { cleanup(); resolve(v); };
    const onDown = e => {
      e.preventDefault();
      e.stopPropagation();
      if (MODIFIER_CODES[e.code]) { lastModifier = MODIFIER_CODES[e.code]; return; }
      lastModifier = null;
      if (!isKnownKey(e.code)) { cleanup(); reject(new Error(`このキーは使えません（${e.code || e.key}）`)); return; }
      done({ key: e.code, mods: modsOf(e) });
    };
    const onUp = e => {
      e.preventDefault();
      if (lastModifier && MODIFIER_CODES[e.code] === lastModifier) done({ key: lastModifier, mods: [] });
    };
    const cleanup = () => {
      window.removeEventListener('keydown', onDown, true);
      window.removeEventListener('keyup', onUp, true);
    };
    window.addEventListener('keydown', onDown, true);
    window.addEventListener('keyup', onUp, true);
    signal?.addEventListener('abort', () => done(null));
  });
}
