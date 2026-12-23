const find = selector => document.querySelector(selector);
const lang = document.documentElement.lang;
const assets = new URL('assets/', document.currentScript.src);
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
  screenImage.src = new URL(lang + '-' + mode + '.webp', assets);
}

function updateFeature() {
  const topic = find('.topics details[open]');
  if (topic) find('.illustration img').src = new URL(topic.dataset.art + '-' + lang + '.svg', assets);
}

for (const topic of topics) {
  topic.addEventListener('toggle', updateFeature);
}

const other = find('#other-language');
function switchLanguage() {
  const url = new URL(other.href);
  url.search = location.search;
  url.searchParams.delete('lang');
  url.hash = location.hash;
  return url;
}

find('#language').addEventListener('change', event => {
  if (event.target.value !== lang) location.assign(switchLanguage());
});

// Keep previously shared ?lang=en and ?lang=zh-CN links working.
const requested = new URLSearchParams(location.search).get('lang');
if (requested === other.hreflang) location.replace(switchLanguage());

const modes = document.querySelectorAll('[data-mode]');
for (const option of modes) {
  option.addEventListener('click', () => {
    for (const button of modes) button.setAttribute('aria-pressed', String(button === option));
    updateScreen();
  });
}

find('#preview')?.addEventListener('click', () => {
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
    find('#package .warning').textContent = lang === 'en'
      ? 'Administrator access is required. Verify the SHA-256 hash before running the file.'
      : '运行时会请求管理员权限，请先核对 SHA-256 校验值。';
    if (article.id === 'installer') {
      find('#package .warning').textContent += lang === 'en' ? ' The installer is unsigned.' : '此安装包未签名。';
    }
    const download = find('#package a');
    download.href = asset.href;
    download.replaceChildren(...asset.cloneNode(true).childNodes);
    packageDialog.showModal();
  });
}

for (const dialog of [viewer, packageDialog].filter(Boolean)) {
  dialog.addEventListener('click', event => {
    if (event.target !== dialog) return;
    const box = dialog.getBoundingClientRect();
    if (event.clientX < box.left || event.clientX > box.right ||
        event.clientY < box.top || event.clientY > box.bottom) dialog.close();
  });
}
