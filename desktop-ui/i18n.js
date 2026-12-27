import { localeText } from './translations.js';
import { messageKeys, messages } from './messages.js';
// The English source strings are also the fallback for unknown messages.
export const languages = {
  en: 'English', de: 'Deutsch', es: 'Español', fr: 'Français',
  it: 'Italiano', pt: 'Português', ru: 'Русский', zh: '简体中文',
  ja: '日本語', ko: '한국어', ar: 'العربية', nl: 'Nederlands',
  pl: 'Polski', tr: 'Türkçe', uk: 'Українська', hi: 'हिन्दी',
  id: 'Bahasa Indonesia', vi: 'Tiếng Việt'
};
export const uiLabels = {
  en:['Advanced view','Simple view','Clear finished','Browse','sec','min'],
  de:['Erweiterte Ansicht','Einfache Ansicht','Fertige entfernen','Auswählen','Sek.','Min.'],
  es:['Vista avanzada','Vista simple','Quitar terminados','Buscar','s','min'],
  fr:['Vue avancée','Vue simple','Effacer les fichiers terminés','Parcourir','s','min'],
  it:['Vista avanzata','Vista semplice','Rimuovi completati','Sfoglia','s','min'],
  pt:['Vista avançada','Vista simples','Limpar concluídos','Procurar','s','min'],
  ru:['Расширенный режим','Простой режим','Убрать завершённые','Выбрать','с','мин'],
  zh:['高级视图','简洁视图','清除已完成','浏览','秒','分'],
  ja:['詳細表示','シンプル表示','完了分を消去','参照','秒','分'],
  ko:['고급 보기','간단히 보기','완료 항목 지우기','찾아보기','초','분'],
  ar:['عرض متقدم','عرض بسيط','مسح المكتمل','استعراض','ث','د'],
  nl:['Uitgebreide weergave','Eenvoudige weergave','Voltooide wissen','Bladeren','sec','min'],
  pl:['Widok zaawansowany','Widok prosty','Usuń zakończone','Przeglądaj','s','min'],
  tr:['Gelişmiş görünüm','Basit görünüm','Tamamlananları temizle','Gözat','sn','dk'],
  uk:['Розширений режим','Простий режим','Очистити завершені','Огляд','с','хв'],
  hi:['उन्नत दृश्य','सरल दृश्य','पूर्ण हटाएँ','ब्राउज़ करें','सेकंड','मिनट'],
  id:['Tampilan lanjutan','Tampilan sederhana','Hapus yang selesai','Telusuri','dtk','mnt'],
  vi:['Chế độ nâng cao','Chế độ đơn giản','Xóa mục đã xong','Duyệt','giây','phút']
};
export const ui = key => uiLabels[current]?.[key] || uiLabels.en[key];

const keys = `LOCAL STUDIO
Local
Settings
SHEET MUSIC RECOGNITION
From sheet music to MIDI
Recognize sheet music images and PDFs locally and export them as MIDI.
CONVERSION
Export options
Default BPM
BPM override (blank = detected)
Automatic
Transpose (semitones)
PDF pages
All, e.g. 1-3,5
MIDI included
Drop files here
PNG, JPG, TIFF or PDF · up to 100 MB per file
Select files
Select files or drop them here
PROCESSING
Queue
No files added yet.
DETAILS
Preview
Original will appear here
Select an item from the queue.
OMR diagnostics
Diagnostic image
DIAGNOSTICS
Log
Expand
Collapse
LOCAL
Close
Leave paths blank to use the bundled engines.
Bundled runtime
Bundled folder
Bundled engine
Audiveris app folder
Output folder
Find system installations
PDF-DPI
Timeout per step (s)
Target staff spacing (px)
Crop white margins
Save
Loading preview …
Preview unavailable
Original
Status
Save MIDI
Show in folder
No diagnostic images available.
Native Shell
Local engines
Pending
Start
Render
OMR
MIDI
Done
Error
Language`.split('\n');

const translations = Object.fromEntries(
  Object.entries(localeText).map(([language, text]) => [language, text.split('|').map(s => s.trim())])
);
const messageTranslations = Object.fromEntries(
  Object.entries(messages).map(([language, text]) => [language, text.split('|').map(s => s.trim())])
);

export function translate(message, language) {
  const messageIndex = messageKeys.findIndex(key => message === key || message.startsWith(key + ' '));
  if (messageIndex >= 0 && messageTranslations[language]?.[messageIndex])
    return messageTranslations[language][messageIndex] + message.slice(messageKeys[messageIndex].length);
  const index = keys.indexOf(message);
  return index < 0 || !translations[language] ? message : (translations[language][index] || message);
}

export function validateTranslations() {
  const ui = Object.entries(translations).map(([language, entries]) => ({
    language, expected: keys.length, actual: entries.length
  })).filter(item => item.expected !== item.actual);
  const errors = Object.entries(messageTranslations).map(([language, entries]) => ({
    language, expected: messageKeys.length, actual: entries.length
  })).filter(item => item.expected !== item.actual);
  const missing = Object.keys(languages).filter(language => language !== 'en' &&
    (!translations[language] || !messageTranslations[language])).map(language => ({ language, missing: true }));
  return [...ui, ...errors, ...missing];
}

let current = 'en';
export const t = message => translate(message, current);
export function initLanguage(onChange) {
  const select = document.getElementById('language');
  for (const [code, name] of Object.entries(languages)) {
    const option = document.createElement('option');
    option.value = code; option.textContent = name; select.append(option);
  }
  const nodes = [];
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (walker.nextNode()) {
    const node = walker.currentNode;
    if (node.parentElement?.closest('script, style, select')) continue;
    const source = node.textContent.trim();
    if (keys.includes(source) || messageKeys.includes(source)) nodes.push([node, source, node.textContent]);
  }
  const attributes = [];
  for (const node of document.querySelectorAll('[placeholder], [aria-label]')) {
    for (const attr of ['placeholder', 'aria-label']) {
      const source = node.getAttribute(attr);
      if (keys.includes(source)) attributes.push([node, attr, source]);
    }
  }
  function apply(code) {
    current = Object.hasOwn(languages, code) ? code : 'en';
    document.documentElement.lang = current;
    document.documentElement.dir = current === 'ar' ? 'rtl' : 'ltr';
    select.value = current;
    for (const [node, source, original] of nodes)
      node.textContent = original.replace(source, t(source));
    for (const [node, attr, source] of attributes) node.setAttribute(attr, t(source));
  }
  let saved = 'en';
  try { saved = localStorage.getItem('sheet2midi-language') || 'en'; } catch {}
  apply(saved);
  select.addEventListener('change', () => {
    apply(select.value);
    try { localStorage.setItem('sheet2midi-language', current); } catch {}
    onChange?.();
  });
}
