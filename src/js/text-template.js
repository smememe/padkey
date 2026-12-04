// Dynamic local date/time placeholder expansion for Text actions.
// Keep token set in sync with `src-tauri/src/actions.rs::expand_text_template`.

export const TEXT_TOKEN_CHIPS = [
  { token: '{datetime}', label: '+ 日時', title: '{datetime} (例: 2026-12-04_19-05-19)' },
  { token: '{date}', label: '+ 日付', title: '{date} (例: 2026-12-04)' },
  { token: '{time}', label: '+ 時刻', title: '{time} (例: 19-05-19)' },
];

const TOKEN_RE = /\{(datetime|date|time|yyyy|MM|dd|HH|mm|ss)\}/g;

export function hasDateTimeToken(text) {
  if (typeof text !== 'string' || !text.includes('{')) return false;
  TOKEN_RE.lastIndex = 0;
  return TOKEN_RE.test(text);
}

function pad2(n) {
  return String(n).padStart(2, '0');
}

function pad4(n) {
  return String(n).padStart(4, '0');
}

export function expandTextTemplate(text, now = new Date()) {
  if (typeof text !== 'string' || !text.includes('{')) return text ?? '';
  const yyyy = pad4(now.getFullYear());
  const MM = pad2(now.getMonth() + 1);
  const dd = pad2(now.getDate());
  const HH = pad2(now.getHours());
  const mm = pad2(now.getMinutes());
  const ss = pad2(now.getSeconds());
  const map = {
    datetime: `${yyyy}-${MM}-${dd}_${HH}-${mm}-${ss}`,
    date: `${yyyy}-${MM}-${dd}`,
    time: `${HH}-${mm}-${ss}`,
    yyyy,
    MM,
    dd,
    HH,
    mm,
    ss,
  };
  return text.replace(TOKEN_RE, (_, key) => map[key]);
}
