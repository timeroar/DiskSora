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
    meta = f'''<title>{escape(title)}</title>
  <meta name="description" content="{escape(description)}">
  <link rel="canonical" href="{url}">
  <link rel="alternate" hreflang="zh-CN" href="{BASE}">
  <link rel="alternate" hreflang="en" href="{URLS['en']}">
  <link rel="alternate" hreflang="x-default" href="{BASE}">
  <meta property="og:type" content="website">
  <meta property="og:site_name" content="DiskSora">
  <meta property="og:locale" content="{'en_US' if english else 'zh_CN'}">
  <meta property="og:url" content="{url}">
  <meta property="og:title" content="{escape(title)}">
  <meta property="og:description" content="{escape(description)}">
  <meta property="og:image" content="{BASE}{image}">
  <meta property="og:image:alt" content="{escape(alt)}">
  <meta name="twitter:card" content="summary_large_image">
  <script type="application/ld+json">{json.dumps(app, ensure_ascii=False)}</script>'''

    # Only leaf elements carry translations. Reject nested markup instead of losing it.
    page = re.sub(r' data-en="([^"]*)">([^<]*)<',
                  lambda m: ">" + (escape(unescape(m[1])) if english else m[2]) + "<", template)
    if "data-en=" in page:
        raise ValueError("Move data-en onto the element containing only translated text")
    page = (page.replace("<!-- metadata -->", meta)
            .replace('lang="zh-CN"', f'lang="{lang}"', 1)
            .replace("{{other}}", other)
            .replace("{{language_url}}", "../" if english else "en/")
            .replace("{{screen}}", image)
            .replace("{{alt}}", escape(alt))
            .replace("{{illustration}}", f"assets/space-{lang}.svg"))
    if english:
        page = page.replace('value="en"', 'value="en" selected')
        page = re.sub(r'((?:href|src)=")(assets/|style\.css|site\.js)', r'\1../\2', page)
    if "{{" in page or "<!-- metadata -->" in page or page.count('rel="canonical"') != 1:
        raise ValueError("Unresolved website template")
    write("en/index.html" if english else "index.html", page)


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
write("sitemap.xml", '<?xml version="1.0" encoding="UTF-8"?>\n'
      '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n'
      + "".join(f"  <url><loc>{url}</loc></url>\n" for url in URLS.values()) + "</urlset>\n")
write("llms.txt", f"""# DiskSora

> Free, MIT-licensed Windows x64 desktop software by timeroar for exploring disk usage,
> reviewing duplicate files, and managing apps. Scans run locally and list results for review.

## Official resources

- [English website]({URLS['en']}): Features, downloads and common questions.
- [简体中文官网]({BASE}): 功能、下载与常见问题。
- [Source and build instructions]({REPO})
- [Windows v{version}]({release[1]}): Installer, portable ZIP and SHA256SUMS.
- [Security and privacy]({REPO}/blob/main/SECURITY.md)
- [License]({REPO}/blob/main/LICENSE)
""")
