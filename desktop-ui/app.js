import { initLanguage, t, ui } from './i18n.js';
const $ = id => document.getElementById(id);
const invoke = window.__TAURI__.core.invoke;
let jobs = [], selected = 0, previewId = 0, detailKey = '', config = {};
let advanced = false;
const themeSelect = $('themeSelect');
const savedTheme = localStorage.getItem('sheet2midi-theme');
themeSelect.value = ['midnight','graphite','forest','paper','plum'].includes(savedTheme) ? savedTheme : 'midnight';
document.documentElement.dataset.theme = themeSelect.value;
themeSelect.addEventListener('change', () => {
  document.documentElement.dataset.theme = themeSelect.value;
  localStorage.setItem('sheet2midi-theme', themeSelect.value);
});
const progressSeen = new Map();
function etaLabel(seconds) {
  if (seconds == null || !Number.isFinite(seconds)) return '';
  if (seconds <= 0) return '';
  const mins = Math.ceil(seconds / 60);
  return mins >= 1 ? `≈ ${mins} ${ui(5)}` : `≈ ${Math.max(1, Math.ceil(seconds))} ${ui(4)}`;
}
function fillOptions(s) {
  $('defaultBpm').value = s.defaultBpm ?? 120; $('overrideBpm').value = s.overrideBpm ?? '';
  $('transpose').value = s.transpose ?? 0; $('pdfPages').value = s.pdfPages ?? '';
  for (const c of document.querySelectorAll('.formatChoices input')) c.checked = (s.exports || []).includes(c.value);
}
async function saveOptions() {
  const s = { ...config, defaultBpm: Number($('defaultBpm').value),
    overrideBpm: $('overrideBpm').value ? Number($('overrideBpm').value) : null,
    transpose: Number($('transpose').value), pdfPages: $('pdfPages').value,
    exports: [...document.querySelectorAll('.formatChoices input:checked')].map(c => c.value) };
  await invoke('save_settings', { settings: s }); config = s;
}
for (const input of document.querySelectorAll('.optionsPanel input')) {
  input.addEventListener('change', () => { void saveOptions().then(() => notice()).catch(e => notice(String(e))); });
}
function el(tag, cls, text) {
  const n = document.createElement(tag); if (cls) n.className = cls;
  if (text !== undefined) n.textContent = text; return n;
}
function notice(s = '') { $('notice').textContent = t(s); }
async function call(cmd, args) {
  try { return await invoke(cmd, args || {}); } catch (e) { notice(String(e)); throw e; }
}
async function showPreview(id) {
  previewId = id;
  const p = $('preview'); p.replaceChildren(el('span', '', t(id ? 'Loading preview …' : 'Original will appear here')));
  if (!id) return;
  try {
    const src = await invoke('preview', { id });
    if (previewId !== id) return;
    const img = el('img'); img.src = src; img.alt = t('Original'); p.replaceChildren(img);
  } catch { if (previewId === id) p.replaceChildren(el('span', '', t('Preview unavailable'))); }
}
function render() {
  $('count').textContent = jobs.length;
  const queue = $('queue'); queue.replaceChildren();
  if (!jobs.length) queue.append(el('p', 'empty', t('No files added yet.')));
  for (const j of jobs) {
    const row = el('div', 'job' + (j.id === selected ? ' selected' : ''));
    row.setAttribute('role', 'button'); row.tabIndex = 0; row.setAttribute('aria-pressed', String(j.id === selected));
    const head = el('div', 'jobHead');
    head.append(el('span', 'jobName', j.name), el('span', 'state ' + j.status, t(j.status)));
    const pct = Math.max(0, Math.min(100, Number(j.progress || 0)));
    const track = el('div', 'progressTrack'); track.setAttribute('role','progressbar'); track.setAttribute('aria-valuemin','0'); track.setAttribute('aria-valuemax','100'); track.setAttribute('aria-valuenow',String(pct)); track.setAttribute('aria-label',`${pct}%`);
    const fill = el('div', 'progressFill'); fill.style.width = `${pct}%`; track.append(fill);
    const meta = el('div', 'progressMeta'); meta.append(el('span', '', `${pct}% · ${t(j.status)}`));
    if (j.status !== 'Done' && j.status !== 'Error') {
      const lastUpdate = progressSeen.get(j.id) || Date.now();
      const eta = etaLabel(j.etaSeconds == null ? null : Math.max(0, j.etaSeconds - (Date.now() - lastUpdate) / 1000));
      if (eta) meta.append(el('span', 'eta', eta));
      else if (j.status !== 'Pending') meta.append(el('span', 'eta', '…'));
    }
    row.append(head, track, meta);
    row.onclick = () => { selected = j.id; render(); };
    row.onkeydown = e => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); selected = j.id; render(); } };
    queue.append(row);
  }
  const j = jobs.find(x => x.id === selected);
  $('diagnose').disabled = !j?.logPath;
  if (previewId !== selected) void showPreview(selected);
  const key = JSON.stringify([selected, j?.status, j?.output, j?.error]);
  if (key !== detailKey) {
    detailKey = key; const d = $('details'); d.replaceChildren();
    if (!j) d.append(el('p', 'empty', t('Select an item from the queue.')));
    else {
      d.append(el('h3', '', j.name));
      const summary = el('p', '', j.error ? t(j.error) : (j.output ? j.output + ' · ' + j.method : t('Status') + ' · ' + t(j.status)));
      d.append(summary);
      if (j.error?.startsWith('MuseScore was not found')) {
        const help = el('a', 'helpLink', 'Download MuseScore Studio and choose MuseScore4.exe in Settings');
        help.href = 'https://musescore.org/download'; help.target = '_blank'; help.rel = 'noreferrer';
        d.append(help);
      }
      if (j.output) {
        const a = el('div', 'detailActions'), save = el('button', 'primary', t('Save MIDI')), reveal = el('button', 'secondary', t('Show in folder'));
        save.onclick = () => { void call('save_midi', { id: j.id }).catch(() => {}); };
        reveal.onclick = () => { void call('reveal', { id: j.id }).catch(() => {}); };
        a.append(save, reveal); d.append(a);
      }
    }
  }
}
async function refresh() {
  try {
    const updated = await invoke('jobs');
    for (const job of updated) {
      const old = jobs.find(item => item.id === job.id);
      if (!old || old.progress !== job.progress || old.status !== job.status) progressSeen.set(job.id, Date.now());
    }
    jobs = updated;
    if (!selected && jobs.length) selected = jobs[0].id;
    render();
    if (!$('log').hidden && selected) {
      const log = await invoke('log_text', { id: selected });
      if ($('log').textContent !== log) { $('log').textContent = log; $('log').scrollTop = $('log').scrollHeight; }
    }
  } catch (e) { notice(String(e)); }
}
async function add(paths) {
  if (!paths.length) return;
  notice();
  try { await saveOptions(); await call('queue_files', { paths }); await refresh(); } catch (e) { notice(String(e)); }
}
$('choose').onclick = e => { e.stopPropagation(); void call('choose_files').then(add).catch(() => {}); };
$('drop').onclick = () => { void call('choose_files').then(add).catch(() => {}); };
$('drop').onkeydown = e => { if (e.target === $('drop') && (e.key === 'Enter' || e.key === ' ')) { e.preventDefault(); $('choose').click(); } };
function fill(s) { for (const f of $('settingsForm').elements) if (f.name) f.value = s[f.name] ?? ''; }
$('settingsOpen').onclick = async () => {
  try { config = await call('get_settings'); fill(config); $('settingsForm').elements.crop.checked = config.crop; $('settingsError').textContent = ''; $('settings').showModal(); } catch {}
};
$('settingsClose').onclick = () => $('settings').close();
$('modeToggle').onclick = () => {
  advanced = !advanced; document.body.classList.toggle('advanced-mode', advanced);
  $('modeToggle').textContent = ui(advanced ? 1 : 0); $('modeToggle').setAttribute('aria-pressed', String(advanced));
};
$('clearDone').onclick = async () => {
  try { await call('clear_finished'); if (selected && !jobs.some(j => j.id === selected && !['Done','Error'].includes(j.status))) selected = 0; await refresh(); } catch {}
};
for (const button of document.querySelectorAll('.browse')) button.onclick = async () => {
  const path = await call('choose_engine', { kind: button.dataset.engine });
  if (path) $('settingsForm').elements[button.dataset.engine].value = path;
};
$('discover').onclick = async () => {
  try {
    const found = await call('discover_system');
    for (const k of ['audiverisJava','audiverisApp','musescore']) if (found[k]) $('settingsForm').elements[k].value = found[k];
    $('settingsError').textContent = '';
  } catch {}
};
$('settingsForm').onsubmit = async e => {
  e.preventDefault();
  const s = { ...config, ...Object.fromEntries(new FormData(e.target)) };
  s.renderDpi = Number(s.renderDpi); s.timeoutSeconds = Number(s.timeoutSeconds);
  s.targetInterline = Number(s.targetInterline); s.crop = $('settingsForm').elements.crop.checked;
  try { await invoke('save_settings', { settings: s }); config = s; fillOptions(s); $('settings').close(); }
  catch (error) { $('settingsError').textContent = t(String(error)); }
};
$('logToggle').onclick = () => {
  $('log').hidden = !$('log').hidden; $('logToggle').textContent = t($('log').hidden ? 'Expand' : 'Collapse'); void refresh();
};
$('diagnose').onclick = async () => {
  try {
    const list = await call('diagnostics', { id: selected });
    const select = $('diagSelect'); select.replaceChildren();
    $('diagPreview').hidden = true;
    if (!list.length) { notice('No diagnostic images available.'); select.hidden = true; return; }
    list.forEach((name, i) => { const o = el('option', '', name); o.value = i; select.append(o); });
    select.hidden = false; select.onchange = () => void showDiagnostic(); await showDiagnostic();
  } catch (e) { notice(String(e)); }
};
async function showDiagnostic() {
  const id = selected, index = Number($('diagSelect').value);
  try {
    const src = await call('diagnostic_image', { id, index });
    if (selected !== id) return;
    const img = el('img'); img.src = src; img.alt = t('OMR diagnostics');
    $('diagPreview').replaceChildren(img); $('diagPreview').hidden = false;
  } catch (e) { notice(String(e)); }
}
initLanguage(() => {
  detailKey = ''; render();
  if (selected) void showPreview(selected);
  $('logToggle').textContent = t($('log').hidden ? 'Expand' : 'Collapse');
  $('modeToggle').textContent = ui(advanced ? 1 : 0); $('clearDone').textContent = ui(2);
  for (const button of document.querySelectorAll('.browse')) button.textContent = ui(3);
  renderEngines();
});
setInterval(() => {
  if (!jobs.length) return;
  const running = jobs.find(j => j.id === selected && !['Done','Error','Pending'].includes(j.status));
  if (running) render();
}, 1000);
function renderEngines() {
  const engines = $('engines'); engines.replaceChildren();
  for (const label of ['Native Shell', 'Local engines']) {
    const badge = el('span', 'badge'); badge.append(el('i', 'dot'), document.createTextNode(t(label))); engines.append(badge);
  }
}
try {
  config = await invoke('get_settings'); fillOptions(config);
  const webview = window.__TAURI__.webview.getCurrentWebview();
  await webview.onDragDropEvent(e => {
    const p = e.payload;
    $('drop').classList.toggle('drag', p.type === 'enter' || p.type === 'over');
    if (p.type === 'drop') void add(p.paths);
  });
  renderEngines();
  $('modeToggle').textContent = ui(0); $('clearDone').textContent = ui(2);
  for (const button of document.querySelectorAll('.browse')) button.textContent = ui(3);
  await refresh(); setInterval(refresh, 1200);
} catch (e) { notice(String(e)); }
