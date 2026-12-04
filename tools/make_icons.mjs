// Builds src/js/icon-data.js from the Lucide SVGs in src/icons (ISC, see src/icons/LICENSE-lucide.txt).
// Run: node tools/make_icons.mjs
import { readFileSync, writeFileSync } from 'node:fs';

// [group label, [[icon name, Japanese name], ...]]
const GROUPS = [
  ['記号', [['square', '四角'], ['square-filled', '四角 (塗り)'], ['square-half', '四角 (半分の濃さ)'], ['square-half-noborder', '四角 (半分の濃さ・枠なし)'], ['circle', '丸'], ['circle-filled', '丸 (塗り)'], ['circle-half', '丸 (半分の濃さ)'], ['circle-half-noborder', '丸 (半分の濃さ・枠なし)'], ['dot-filled', '小さい黒丸'], ['dot-outline', '小さい丸'], ['dot-half', '小さい丸 (半分の濃さ)'], ['dot-half-noborder', '小さい丸 (半分の濃さ・枠なし)'], ['triangle', '三角'], ['triangle-filled', '三角 (塗り)'], ['triangle-half', '三角 (半分の濃さ)'], ['triangle-half-noborder', '三角 (半分の濃さ・枠なし)'], ['star', '星'], ['star-filled', '星 (塗り)'], ['star-half', '星 (半分の濃さ)'], ['star-half-noborder', '星 (半分の濃さ・枠なし)'], ['heart', 'ハート'], ['heart-filled', 'ハート (塗り)'], ['heart-half', 'ハート (半分の濃さ)'], ['heart-half-noborder', 'ハート (半分の濃さ・枠なし)'], ['diamond', 'ひし形'], ['diamond-filled', 'ひし形 (塗り)'], ['diamond-half', 'ひし形 (半分の濃さ)'], ['diamond-half-noborder', 'ひし形 (半分の濃さ・枠なし)'], ['pentagon', '五角形'], ['pentagon-filled', '五角形 (塗り)'], ['pentagon-half', '五角形 (半分の濃さ)'], ['pentagon-half-noborder', '五角形 (半分の濃さ・枠なし)'], ['hexagon', '六角形'], ['hexagon-filled', '六角形 (塗り)'], ['hexagon-half', '六角形 (半分の濃さ)'], ['hexagon-half-noborder', '六角形 (半分の濃さ・枠なし)'], ['octagon', '八角形'], ['octagon-filled', '八角形 (塗り)'], ['octagon-half', '八角形 (半分の濃さ)'], ['octagon-half-noborder', '八角形 (半分の濃さ・枠なし)']]],
  ['吹き出し', [['message-circle', '吹き出し (丸)'], ['message-square', '吹き出し (角)'], ['message-circle-more', '吹き出し (丸・…)'], ['message-square-more', '吹き出し (角・…)']]],
  ['描く', [['pen', 'ペン'], ['pen-tool', 'ペンツール'], ['pencil', '鉛筆'], ['paintbrush', '筆'], ['brush', 'ブラシ'], ['spray-can', 'スプレー'], ['spatter', 'スパッタリング'], ['eraser', '消しゴム'], ['paint-bucket', 'バケツ'], ['pipette', 'スポイト'], ['highlighter', 'マーカー'], ['droplet', '水彩'], ['droplets', '墨'], ['sparkles', 'デコレーション'], ['blend', '色混ぜ'], ['stamp', 'コピースタンプ'], ['brush-cleaning', 'ごみ取り']]],
  ['選ぶ・切る', [['lasso', '投げ縄'], ['lasso-select', '投げ縄選択'], ['square-dashed', '矩形選択'], ['wand-sparkles', '自動選択'], ['mouse-pointer-2', 'オブジェクト'], ['spline-pointer', '制御点'], ['pen-line', '線修正'], ['crop', '切り抜き'], ['move', '移動'], ['scissors', 'ハサミ']]],
  ['表示', [['zoom-in', '拡大'], ['zoom-out', '縮小'], ['hand', '手のひら'], ['rotate-ccw', '左に回転'], ['rotate-cw', '右に回転'], ['flip-horizontal-2', '左右反転'], ['flip-vertical-2', '上下反転'], ['maximize', '全体表示']]],
  ['レイヤー', [['layers', 'レイヤー'], ['eye', '表示'], ['eye-off', '非表示'], ['lock', 'ロック'], ['lock-open', 'ロック解除'], ['copy', '複製'], ['trash-2', '削除']]],
  ['文字・図形・色', [['type', '文字'], ['ruler', '定規'], ['grip', 'トーン (点)'], ['dots-square', '点 (四角に4つ)'], ['dots-diamond', '点 (ひし形に4つ)'], ['dots-three', '点 (3つ)'], ['link', '鎖'], ['align-justify', 'トーン (線)'], ['crosshatch', 'カケアミ'], ['crosshatch-sparse', 'カケアミ (粗い)'], ['crosshatch-large', 'カケアミ (大)'], ['double-line-h', '二重線 (横)'], ['double-line-v', '二重線 (縦)'], ['double-line-diag', '二重線 (斜め)'], ['triple-line-h', '三重線 (横)'], ['triple-line-v', '三重線 (縦)'], ['triple-line-diag', '三重線 (斜め)'], ['lines-cross-2', '線 (2本ずつ交差)'], ['lines-cross-3', '線 (3本ずつ交差)'], ['lines-cross-2-diag', '線 (2本ずつ交差・斜め)'], ['lines-cross-3-diag', '線 (3本ずつ交差・斜め)'], ['gradient-steps', 'グラデーション'], ['gradient-steps-noborder', 'グラデーション (枠なし)'], ['badge', 'ギザギザの丸'], ['sun-dim', '点の輪'], ['circle-dashed', '破線の丸'], ['waves', '波'], ['brick-wall', 'レンガ'], ['grid-3x3', 'グリッド'], ['slash', '直線'], ['spline', '曲線'], ['layout-panel-left', 'コマ枠'], ['square-split-horizontal', '枠線カット'], ['focus-lines-edge', '集中線'], ['focus-lines', '集中線 (フラッシュ)'], ['loader', '集中線 (粗い)'], ['speed-lines', '流線'], ['sparkle', 'フラッシュ'], ['zap', '稲妻'], ['palette', 'パレット'], ['contrast', '明暗']]],
  ['モチーフ', [['flower', '花'], ['flower-2', '花 2'], ['sprout', '芽'], ['leaf', '葉'], ['trees', '木'], ['house', '家'], ['building', 'ビル'], ['building-2', '建物'], ['user', '人'], ['users', '人 (複数)'], ['person-standing', '立ち姿'], ['shirt', '服飾'], ['ribbon', 'リボン'], ['mountain', '自然風景']]],
  ['3D・道具', [['box', '立方体'], ['rotate-3d', '3D 回転'], ['move-3d', '3D 移動'], ['axis-3d', '3D 軸'], ['wrench', 'レンチ'], ['hammer', 'ハンマー'], ['lamp-desk', 'ライトテーブル'], ['film', 'タイムライン']]],
  ['一般', [['letter-a', 'アクション (A)'], ['corner-down-left', 'Enter'], ['undo-2', '取り消し'], ['redo-2', 'やり直し'], ['save', '保存'], ['folder-open', '開く'], ['printer', '印刷'], ['clipboard-paste', '貼り付け'], ['search', '検索'], ['arrow-up', '上'], ['arrow-down', '下'], ['arrow-left', '左'], ['arrow-right', '右'], ['arrow-up-down', '上下'], ['arrow-left-right', '左右'], ['toggle-left', 'トグル (オフ)'], ['toggle-right', 'トグル (オン)'], ['plus', 'プラス'], ['minus', 'マイナス'], ['check', 'チェック'], ['x', 'バツ'], ['play', '再生'], ['settings', '設定']]],
];

const inner = name => {
  const svg = readFileSync(new URL(`../src/icons/${name}.svg`, import.meta.url), 'utf8');
  const body = svg.slice(svg.indexOf('>', svg.indexOf('<svg')) + 1, svg.lastIndexOf('</svg>'));
  return body.replace(/\s*\n\s*/g, '').trim();
};

const icons = {};
for (const [, items] of GROUPS) for (const [name] of items) icons[name] = inner(name);

const out = `// Generated by tools/make_icons.mjs from Lucide (https://lucide.dev, ISC License). Do not edit.
// Each value is the inner markup of a 24×24 stroke icon (stroke="currentColor").

export const ICON_GROUPS = ${JSON.stringify(GROUPS.map(([label, items]) => ({ label, items: items.map(([name, ja]) => ({ name, ja })) })), null, 2)};

export const ICONS = ${JSON.stringify(icons, null, 2)};
`;
writeFileSync(new URL('../src/js/icon-data.js', import.meta.url), out);
console.log(`icons: ${Object.keys(icons).length}`);
