const find = selector => document.querySelector(selector);
const language = find('#language');
const screenImage = find('#screen');
const nav = find('#nav');
const menu = find('#menu');
const viewer = find('#viewer');
const packageDialog = find('#package');
const topics = document.querySelectorAll('.topics details');

function setMenu(open) {
  nav.classList.toggle('open', open);
  menu.setAttribute('aria-expanded', String(open));
}

menu.addEventListener('click', () => setMenu(!nav.classList.contains('open')));
document.addEventListener('click', event => {
  if (!menu.contains(event.target)) setMenu(false);
});
document.addEventListener('keydown', event => {
  if (event.key === 'Escape' && nav.classList.contains('open')) {
    setMenu(false);
    menu.focus();
  }
});

function updateScreen() {
  const mode = find('[data-mode][aria-pressed="true"]').dataset.mode;
  screenImage.src = 'assets/' + language.value + '-' + mode + '.webp';
}

function updateFeature() {
  const topic = find('.topics details[open]');
  if (topic) find('.illustration img').src = 'assets/' + topic.dataset.art + '-' + language.value + '.svg';
}

for (const topic of topics) {
  topic.addEventListener('toggle', updateFeature);
}

const originalTitle = document.title;
const description = find('meta[name="description"]');
const originalDescription = description.content;
const originalAlt = screenImage.alt;

function translate(lang) {
  language.value = lang;
  document.documentElement.lang = lang;
  const english = lang === 'en';
  document.title = english ? 'DiskSora — Disk analysis and cleanup for Windows' : originalTitle;
  description.content = english
    ? 'Explore disk usage, find duplicate files, and manage Windows apps. Download the DiskSora installer or portable ZIP for Windows x64.'
    : originalDescription;
  screenImage.alt = english ? 'DiskSora disk usage view with sample folders and a sunburst chart' : originalAlt;
  for (const item of document.querySelectorAll('[data-en]')) {
    item.dataset.zh ??= item.textContent;
    item.textContent = english ? item.dataset.en : item.dataset.zh;
  }
  updateScreen();
  updateFeature();
}

language.addEventListener('change', () => {
  translate(language.value);
  const url = new URL(location.href);
  url.searchParams.set('lang', language.value);
  if (url.protocol !== 'file:') history.replaceState(null, '', url);
  try { localStorage.setItem('disksora-language', language.value); } catch {}
});

let preferred = new URLSearchParams(location.search).get('lang');
try { preferred ||= localStorage.getItem('disksora-language'); } catch {}
translate(preferred === 'en' ? 'en' : 'zh-CN');

const modes = document.querySelectorAll('[data-mode]');
for (const option of modes) {
  option.addEventListener('click', () => {
    for (const button of modes) button.setAttribute('aria-pressed', String(button === option));
    updateScreen();
  });
}

find('#preview').addEventListener('click', () => {
  const image = viewer.querySelector('img');
  image.src = screenImage.src;
  image.alt = screenImage.alt;
  viewer.showModal();
  viewer.querySelector('div').scrollLeft = 0;
});

for (const link of document.querySelectorAll('[data-package]')) {
  link.addEventListener('click', event => {
    if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    const article = document.getElementById(link.dataset.package);
    const asset = article.querySelector('a');
    find('#package-title').textContent = 'DiskSora · ' + article.querySelector('h3').textContent;
    find('#package .instructions').textContent = article.querySelector('p').textContent;
    find('#package strong').textContent = asset.href.split('/').pop();
    find('#package code').textContent = article.dataset.sha;
    find('#package .warning').textContent = language.value === 'en'
      ? 'Administrator access is required. Verify the SHA-256 hash before running the file.'
      : '运行时会请求管理员权限，请先核对 SHA-256 校验值。';
    if (article.id === 'installer') {
      find('#package .warning').textContent += language.value === 'en' ? ' The installer is unsigned.' : '此安装包未签名。';
    }
    find('#package .signin').textContent = find('.access').textContent;
    const download = find('#package a');
    download.href = asset.href;
    download.replaceChildren(...asset.cloneNode(true).childNodes);
    packageDialog.showModal();
  });
}

for (const dialog of [viewer, packageDialog]) {
  dialog.addEventListener('click', event => {
    if (event.target !== dialog) return;
    const box = dialog.getBoundingClientRect();
    if (event.clientX < box.left || event.clientX > box.right ||
        event.clientY < box.top || event.clientY > box.bottom) dialog.close();
  });
}
