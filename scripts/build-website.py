"""Render both languages from the same HTML and release links. No dependencies."""
from html import escape, unescape
import json
from pathlib import Path
import re
import shutil

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "website"
OUT = ROOT / "target" / "website"
BASE = "https://disksora.com/"
REPO = "https://github.com/timeroar/DiskSora"
URLS = {"zh-CN": BASE, "en": BASE + "en/"}
template = (SOURCE / "index.html").read_text(encoding="utf-8")
release = re.search(r'class="release" href="([^"]+/tag/v([\d.]+))"', template)
downloads = re.findall(r'href="(https://github.com/[^"]+/download/[^"]+\.(?:exe|zip))"', template)
if not release or len(downloads) != 2 or any(
    not link.startswith(f"{REPO}/releases/download/v{release[2]}/") for link in downloads
):
    raise ValueError("Expected installer and ZIP links for the displayed release")
version = release[2]


def write(path, content):
    file = OUT / path
    file.parent.mkdir(parents=True, exist_ok=True)
    file.write_text(content, encoding="utf-8", newline="\n")


# The version and review date describe the instructions that were actually checked.
GUIDE_VERSION = "0.1.6"
REVIEWED = "2026-12-23"
SLUGS = ("disk-usage", "duplicates", "uninstall", "compare")
GUIDES = {}


def guide_path(lang, slug):
    return ("/en/" if lang == "en" else "/") + f"guides/{slug}/"


for lang in URLS:
    for slug in SLUGS:
        body = (SOURCE / "guides" / lang / (slug + ".html")).read_text(encoding="utf-8")
        intro = re.match(r"<h1>([^<]+)</h1>\s*<p>([^<]+)</p>", body)
        if not intro or body.count("<h1>") != 1:
            raise ValueError(f"Expected a plain title and summary for {lang}/{slug}")
        title, summary = intro.groups()
        GUIDES[lang, slug] = (title, summary, body)


def reading_list(lang, current=None):
    links = []
    for slug in SLUGS:
        if slug == current:
            continue
        label = GUIDES[lang, slug][0]
        links.append(f'<a href="{guide_path(lang, slug)}">{label}'
                     '<svg class="small" aria-hidden="true"><use href="#arrow"/></svg></a>')
    return '<div class="reading-list">' + "\n".join(links) + '</div>'


def guide_page(lang, slug, shell):
    en = lang == "en"
    title, summary, body = GUIDES[lang, slug]
    path = guide_path(lang, slug)
    url = BASE.rstrip("/") + path
    topic = "Guides and comparisons" if en else "使用教程与软件对比"
    home = "/en/" if en else "/"
    sources = [(f"DiskSora v{GUIDE_VERSION}", REPO + "/releases/tag/v" + GUIDE_VERSION),
               ("Source code" if en else "对应版本源码", REPO + "/tree/v" + GUIDE_VERSION)]
    if slug == "compare":
        sources += [("WizTree", "https://diskanalyzer.com/"), ("WinDirStat", "https://windirstat.net/")]
    citations = " · ".join(f'<a href="{href}">{label}</a>' for label, href in sources)
    info = {
        "@context": "https://schema.org", "@type": "TechArticle",
        "headline": title, "description": summary, "inLanguage": lang,
        "url": url, "mainEntityOfPage": url, "datePublished": REVIEWED, "dateModified": REVIEWED,
        "author": {"@type": "Person", "name": "timeroar", "url": "https://github.com/timeroar"},
        "about": {"@type": "SoftwareApplication", "@id": BASE + "#software", "name": "DiskSora",
                  "operatingSystem": "Windows x64", "softwareVersion": GUIDE_VERSION},
        "citation": [href for _, href in sources],
    }
    image = f"assets/{lang}-light.webp"
    alt = "DiskSora disk usage view" if en else "DiskSora 磁盘占用界面"
    metadata = meta_tags(lang, title + " · DiskSora", summary, image, alt, info, slug)
    content = f'''<main class="reader">
    <div class="crumb"><a href="{home}">DiskSora</a> / <a href="{home}#guides">{topic}</a></div>
    <article>
      <div class="byline">DiskSora {GUIDE_VERSION} · Windows x64 · {"Reviewed" if en else "核对日期"} <time datetime="{REVIEWED}">{REVIEWED}</time></div>
      {body}
      <div class="sources"><strong>{"Official sources" if en else "官方资料"}</strong>{citations}</div>
    </article>
    <section><h2>{"Read next" if en else "继续阅读"}</h2>{reading_list(lang, slug)}</section>
    <a class="button primary" href="{home}#download">{"Download DiskSora" if en else "下载 DiskSora"}</a>
  </main>'''
    prefix = shell[:shell.index("<main>")]
    footer = shell[shell.index("<footer"):shell.index("</footer>") + len("</footer>")]
    other = "zh-CN" if en else "en"
    frame = (prefix + "<!-- article -->\n  " + footer + "\n</body>\n</html>\n")
    frame = (frame.replace('id="top"', 'id="top" class="guide"')
             .replace('<a href="#', f'<a href="{home}#').replace('class="brand" href="#top"', f'class="brand" href="{home}"')
             .replace("{{language_url}}", guide_path(other, slug)))
    write(path.lstrip("/") + "index.html", frame.replace("<!-- metadata -->", metadata).replace("<!-- article -->", content))


def meta_tags(lang, title, description, image, alt, app, slug=None):
    english = lang == "en"
    urls = {locale: BASE.rstrip("/") + guide_path(locale, slug) if slug else home
            for locale, home in URLS.items()}
    url = urls[lang]
    return f'''<title>{escape(title)}</title>
  <meta name="description" content="{escape(description)}">
  <link rel="canonical" href="{url}">
  <link rel="alternate" hreflang="zh-CN" href="{urls['zh-CN']}">
  <link rel="alternate" hreflang="en" href="{urls['en']}">
  <link rel="alternate" hreflang="x-default" href="{urls['zh-CN']}">
  <meta property="og:type" content="{'article' if slug else 'website'}">
  <meta property="og:site_name" content="DiskSora">
  <meta property="og:locale" content="{'en_US' if english else 'zh_CN'}">
  <meta property="og:url" content="{url}">
  <meta property="og:title" content="{escape(title)}">
  <meta property="og:description" content="{escape(description)}">
  <meta property="og:image" content="{BASE}{image}">
  <meta property="og:image:alt" content="{escape(alt)}">
  <meta name="twitter:card" content="summary_large_image">
  <script type="application/ld+json">{json.dumps(app, ensure_ascii=False)}</script>'''


def render(lang, title, description, alt):
    english = lang == "en"
    url = URLS[lang]
    other = "zh-CN" if english else "en"
    image = f"assets/{lang}-light.webp"
    app = {
        "@context": "https://schema.org",
        "@type": "SoftwareApplication",
        "@id": BASE + "#software",
        "name": "DiskSora",
        "url": url,
        "description": description,
        "applicationCategory": "UtilitiesApplication",
        "operatingSystem": "Windows x64",
        "softwareVersion": version,
        "logo": BASE + "assets/disksora.svg",
        "author": {"@type": "Person", "name": "timeroar", "url": "https://github.com/timeroar"},
        "license": REPO + "/blob/main/LICENSE",
        "sameAs": REPO,
        "screenshot": BASE + image,
        "downloadUrl": downloads,
        "releaseNotes": release[1],
        "offers": {"@type": "Offer", "price": 0, "priceCurrency": "USD"},
    }
    meta = meta_tags(lang, title, description, image, alt, app)
    # Only leaf elements carry translations. Reject nested markup instead of losing it.
    page = re.sub(r' data-en="([^"]*)">([^<]*)<',
                  lambda m: ">" + (escape(unescape(m[1])) if english else m[2]) + "<", template)
    if "data-en=" in page:
        raise ValueError("Move data-en onto the element containing only translated text")
    page = (page.replace("{{guides}}", reading_list(lang))
            .replace('lang="zh-CN"', f'lang="{lang}"', 1)
            .replace("{{other}}", other)
            .replace("{{screen}}", image)
            .replace("{{alt}}", escape(alt))
            .replace("{{illustration}}", f"assets/space-{lang}.svg"))
    if english:
        page = page.replace('value="en"', 'value="en" selected')
    page = re.sub(r'((?:href|src)=")(assets/|style\.css|site\.js)', r'\1/\2', page)
    if (page.count("{{language_url}}") != 1 or "{{" in page.replace("{{language_url}}", "")
            or page.count("<!-- metadata -->") != 1):
        raise ValueError("Unresolved website template")
    for slug in SLUGS:
        guide_page(lang, slug, page)
    page = page.replace("{{language_url}}", "/" if english else "/en/")
    write("en/index.html" if english else "index.html", page.replace("<!-- metadata -->", meta))


render("zh-CN", "DiskSora — Windows 磁盘空间分析与重复文件清理工具",
       "DiskSora 是免费的开源 Windows x64 磁盘分析工具。用矩形树图和旭日图查找大文件夹，核对重复文件，管理软件更新。提供安装版和便携版。",
       "DiskSora 磁盘占用界面，显示示例文件夹和旭日图")
render("en", "DiskSora — Free Windows Disk Space Analyzer and Duplicate File Finder",
       "Explore disk usage with treemaps and sunburst charts, review duplicate files and manage app updates. Download the free, open-source Windows x64 installer or portable ZIP.",
       "DiskSora disk usage view with sample folders and a sunburst chart")
for name in ("site.js", "style.css"):
    shutil.copyfile(SOURCE / name, OUT / name)
shutil.copytree(SOURCE / "assets", OUT / "assets", dirs_exist_ok=True)
write("robots.txt", f"User-agent: *\nAllow: /\n\nSitemap: {BASE}sitemap.xml\n")
all_urls = list(URLS.values()) + [BASE.rstrip("/") + guide_path(lang, slug) for lang, slug in GUIDES]
write("sitemap.xml", '<?xml version="1.0" encoding="UTF-8"?>\n'
      '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n'
      + "".join(f"  <url><loc>{url}</loc></url>\n" for url in all_urls) + "</urlset>\n")
guide_links = "\n".join(
    f"- [{title}]({BASE.rstrip('/')}{guide_path(lang, slug)})"
    for (lang, slug), (title, _, _) in GUIDES.items()
)
write("llms.txt", f"""# DiskSora

> Free, MIT-licensed Windows x64 desktop software by timeroar for exploring disk usage,
> reviewing duplicate files, and managing apps. Scans run locally and list results for review.

## Guides and comparisons

{guide_links}

## Official resources

- [English website]({URLS['en']}): Features, downloads and common questions.
- [简体中文官网]({BASE}): 功能、下载与常见问题。
- [Source and build instructions]({REPO})
- [Windows v{version}]({release[1]}): Installer, portable ZIP and SHA256SUMS.
- [Security and privacy]({REPO}/blob/main/SECURITY.md)
- [License]({REPO}/blob/main/LICENSE)
""")
