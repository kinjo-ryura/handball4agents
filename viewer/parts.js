// viewer の 2 つのページで同じ、図の下の項目。src/viewer.rs が埋め込む。
const button = (parent, text, onclick) => {
  const b = document.createElement('button');
  b.textContent = text;
  b.onclick = onclick;
  parent.append(b);
  return b;
};
// 図の下に置く項目。いつも今の選択を見せる。
function item(parent, title, onclick) {
  const b = button(parent, '', onclick);
  b.className = 'item';
  const value = document.createElement('b');
  b.append(Object.assign(document.createElement('small'), { textContent: title }), value);
  return { b, show: (text) => { if (value.textContent !== text) value.textContent = text; } };
}
let opened;
function shut() {
  if (!opened) return;
  const { b, sheet } = opened;
  if (sheet.contains(document.activeElement)) b.focus();
  sheet.hidden = true;
  b.ariaExpanded = false;
  opened = undefined;
}
addEventListener('keydown', (e) => { if (e.key === 'Escape') shut(); });
// 押すと選択肢が開く項目。選択肢は panel に足す。選択肢が増えても、図は狭くならない。
// ふつうは図の上に重ねて、選ぶと閉じる。図を見ながら何度も押すものは、under で図の下に開いたままにする。
function choice(parent, title, under) {
  const made = item(parent, title, () => {
    const again = opened?.sheet === sheet;
    shut();
    if (again) return;
    opened = { b: made.b, sheet };
    sheet.hidden = false;
    made.b.ariaExpanded = true;
    const room = sheet.clientWidth - panel.offsetWidth - 8;
    panel.style.setProperty('--left', `${Math.max(8, Math.min(made.b.getBoundingClientRect().left, room))}px`);
  });
  made.b.ariaExpanded = false;
  const sheet = document.createElement('div'), panel = document.createElement('div');
  sheet.className = under ? 'under' : 'over';
  sheet.hidden = true;
  sheet.append(panel);
  if (under) document.getElementById('bar').prepend(sheet);
  else {
    document.getElementById('stage').append(sheet);
    sheet.onclick = (e) => { if (e.target === sheet || e.target.closest('button')) shut(); };
  }
  return { ...made, panel };
}
