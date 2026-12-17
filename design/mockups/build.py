#!/usr/bin/env python3
import base64
import html
import io
import re
import subprocess
import sys
from pathlib import Path

from PIL import Image

HERE = Path(__file__).resolve().parent
SRC = HERE / "src"
PNG = HERE / "png"
ROOT = HERE.parent.parent
SCALE = 2
MIME = {".woff2": "font/woff2", ".png": "image/png", ".svg": "image/svg+xml", ".jpg": "image/jpeg", ".webp": "image/webp"}
URL_RE = re.compile(r"""url\((['"]?)(?!data:|https?:|#)([^'")]+)\1\)""")


def data_uri(path):
	return f"data:{MIME[path.suffix]};base64,{base64.b64encode(path.read_bytes()).decode()}"


def inline_urls(text, base):
	return URL_RE.sub(lambda m: f'url("{data_uri((base / m.group(2)).resolve())}")', text)


def inline_css(path):
	css = path.read_text()
	css = re.sub(r"@import url\(([^)]+)\);", lambda m: inline_css((path.parent / m.group(1)).resolve()), css)
	return inline_urls(css, path.parent)


def inline_html(src):
	text = src.read_text()
	text = re.sub(r'<link rel="stylesheet" href="([^"]+)">', lambda m: "<style>\n" + inline_css(SRC / m.group(1)) + "\n</style>", text)
	text = inline_urls(text, SRC)
	text = re.sub(r'src="(?!data:|https?:)([^"]+)"', lambda m: f'src="{data_uri(SRC / m.group(1))}"', text)
	return text


def size_of(text):
	m = re.search(r'<meta name="mockup-size" content="(\d+)x(\d+)">', text)
	return (int(m.group(1)), int(m.group(2))) if m else (1280, 800)


def render(page, out, w, h):
	cmd = [
		"google-chrome", "--headless=new", "--disable-gpu", "--no-sandbox", "--hide-scrollbars",
		f"--force-device-scale-factor={SCALE}", f"--window-size={w},{h}", "--virtual-time-budget=4000",
		"--run-all-compositor-stages-before-draw", f"--screenshot={out}", page.as_uri(),
	]
	subprocess.run(cmd, check=True, capture_output=True, timeout=120)
	got = Image.open(out).size
	if got != (w * SCALE, h * SCALE):
		sys.exit(f"{out.name}: expected {w * SCALE}x{h * SCALE}, got {got[0]}x{got[1]}")


def build_screen(src):
	text = inline_html(src)
	out = HERE / src.name
	out.write_text(text)
	PNG.mkdir(exist_ok=True)
	w, h = size_of(text)
	png = PNG / (src.stem + ".png")
	render(out, png, w, h)
	print(f"{src.stem}: {out.stat().st_size // 1024} KB html, {png.stat().st_size // 1024} KB png ({w}x{h} @{SCALE}x)")


def screens():
	return sorted(p for p in SRC.glob("*.html") if not p.name.startswith("_"))


def title_of(src):
	m = re.search(r"<title>([^<]+)</title>", src.read_text())
	return html.unescape(m.group(1)) if m else src.stem


def embedded_image(path, max_w=None):
	img = Image.open(path).convert("RGB")
	if max_w and img.width > max_w:
		img = img.resize((max_w, round(img.height * max_w / img.width)), Image.LANCZOS)
	buf = io.BytesIO()
	img.save(buf, "WEBP", quality=90, method=6)
	return "data:image/webp;base64," + base64.b64encode(buf.getvalue()).decode()


PAGE_CSS = (SRC / "_page.css")


def page_head(title):
	return (f'<!doctype html>\n<html lang="en">\n<head>\n<meta charset="utf-8">\n'
		f'<meta name="viewport" content="width=device-width, initial-scale=1">\n<title>{html.escape(title)}</title>\n'
		f"<style>\n{inline_css(SRC / 'system.css')}\n{inline_urls(PAGE_CSS.read_text(), SRC)}\n</style>\n</head>\n")


def build_index():
	cards = []
	for src in screens():
		png = PNG / (src.stem + ".png")
		cards.append(
			f'<figure class="shot"><img src="{embedded_image(png, 2560)}" alt="{html.escape(title_of(src))}">'
			f'<figcaption><span class="label">{src.stem}</span> {html.escape(title_of(src))} '
			f'<a href="{src.name}">html</a> <a href="png/{png.name}">png</a></figcaption></figure>')
	body = (
		'<body class="doc">\n<header class="hero clouds-band"><div class="hero-in">'
		f'<img class="mark" src="{data_uri(SRC / "assets/logo.svg")}" alt="">'
		'<div><div class="label">agent-screen-recorder · design/mockups</div>'
		'<h1 class="pixel">Control panel mockups</h1>'
		'<p>Rendered with headless Chrome by <code>python3 design/mockups/build.py</code>. '
		'Each screen is a self-contained HTML file next to this page.</p></div></div></header>\n'
		'<main class="gallery">\n' + "\n".join(cards) + "\n</main>\n</body>\n</html>\n")
	(HERE / "index.html").write_text(page_head("agentrec control panel mockups") + body)
	print(f"index.html: {(HERE / 'index.html').stat().st_size // 1024} KB")


def slug(text):
	return re.sub(r"[^a-z0-9 -]", "", text.lower()).replace(" ", "-")


def inline_md(text):
	codes = []

	def stash(m):
		codes.append(f"<code>{html.escape(m.group(1))}</code>")
		return f"\x00{len(codes) - 1}\x00"

	s = html.escape(re.sub(r"`([^`]+)`", stash, text), quote=False)
	s = re.sub(r"\*\*(.+?)\*\*", r"<strong>\1</strong>", s)
	s = re.sub(r"(?<![*\w])\*([^*\s][^*]*)\*(?![*\w])", r"<em>\1</em>", s)
	s = re.sub(r"\[([^\]]+)\]\(([^)\s]+)\)", r'<a href="\2">\1</a>', s)
	return re.sub(r"\x00(\d+)\x00", lambda m: codes[int(m.group(1))], s)


def md_to_html(md):
	lines = md.split("\n")
	out, i, toc = [], 0, []
	while i < len(lines):
		line = lines[i]
		if not line.strip():
			i += 1
			continue
		if line.startswith("```"):
			j = i + 1
			while not lines[j].startswith("```"):
				j += 1
			out.append("<pre><code>" + html.escape("\n".join(lines[i + 1:j])) + "</code></pre>")
			i = j + 1
			continue
		m = re.match(r"(#{1,4}) (.+)", line)
		if m:
			level, text = len(m.group(1)), m.group(2)
			anchor = slug(text)
			if level == 2:
				toc.append((anchor, text))
			out.append(f'<h{level} id="{anchor}">{inline_md(text)}</h{level}>')
			i += 1
			continue
		m = re.match(r"!\[([^\]]*)\]\(([^)]+)\)\s*$", line)
		if m:
			path = (ROOT / m.group(2)).resolve()
			out.append(f'<figure class="shot"><img src="{embedded_image(path, 2560)}" alt="{html.escape(m.group(1))}">'
				f"<figcaption>{inline_md(m.group(1))}</figcaption></figure>")
			i += 1
			continue
		if line.startswith("|"):
			rows = []
			while i < len(lines) and lines[i].startswith("|"):
				rows.append([c.strip().replace("\\|", "|") for c in re.split(r"(?<!\\)\|", lines[i].strip().strip("|"))])
				i += 1
			head, body = rows[0], [r for r in rows[1:] if not re.match(r"^:?-+:?$", r[0])]
			t = "<table><thead><tr>" + "".join(f"<th>{inline_md(c)}</th>" for c in head) + "</tr></thead><tbody>"
			t += "".join("<tr>" + "".join(f"<td>{inline_md(c)}</td>" for c in r) + "</tr>" for r in body)
			out.append(t + "</tbody></table>")
			continue
		if re.match(r"(\s*)([-*]|\d+\.) ", line):
			out.append(md_list(lines, i))
			while i < len(lines) and (re.match(r"\s*([-*]|\d+\.) ", lines[i]) or (lines[i].startswith("  ") and lines[i].strip())):
				i += 1
			continue
		if line.startswith("> "):
			buf = []
			while i < len(lines) and lines[i].startswith("> "):
				buf.append(lines[i][2:])
				i += 1
			out.append("<blockquote>" + inline_md(" ".join(buf)) + "</blockquote>")
			continue
		buf = []
		while i < len(lines) and lines[i].strip() and not re.match(r"(#{1,4} |```|\||!\[|\s*([-*]|\d+\.) |> )", lines[i]):
			buf.append(lines[i].strip())
			i += 1
		out.append("<p>" + inline_md(" ".join(buf)) + "</p>")
	return "\n".join(out), toc


def md_list(lines, i):
	items, stack = [], []
	html_out = []
	base = len(lines[i]) - len(lines[i].lstrip())
	while i < len(lines):
		line = lines[i]
		m = re.match(r"(\s*)([-*]|\d+\.) (.*)", line)
		if m:
			indent = len(m.group(1))
			tag = "ol" if m.group(2)[0].isdigit() else "ul"
			depth = (indent - base) // 2
			while len(stack) > depth + 1:
				html_out.append(f"</li></{stack.pop()}>")
			if len(stack) == depth + 1:
				html_out.append("</li>")
			while len(stack) < depth + 1:
				stack.append(tag)
				html_out.append(f"<{tag}>")
			html_out.append("<li>" + inline_md(m.group(3)))
		elif line.startswith("  ") and line.strip():
			html_out.append(" " + inline_md(line.strip()))
		else:
			break
		i += 1
	while stack:
		html_out.append(f"</li></{stack.pop()}>")
	return "".join(html_out)


def build_report():
	spec = (ROOT / "SPEC.md").read_text()
	title_line, rest = spec.split("\n", 1)
	content, toc = md_to_html(rest)
	nav = "".join(f'<a href="#{a}">{inline_md(t)}</a>' for a, t in toc)
	body = (
		'<body class="doc">\n<header class="hero clouds-band"><div class="hero-in">'
		f'<img class="mark" src="{data_uri(SRC / "assets/logo.svg")}" alt="">'
		'<div><div class="label">agent-screen-recorder · product spec · 16 Dec 2026 · updated 17 Dec 2026</div>'
		f'<h1 class="pixel">{inline_md(title_line.lstrip("# "))}</h1>'
		'<p>Branch <code>spec/control-panel-meetings</code>. Source: <code>SPEC.md</code>. '
		'Mockups: <code>design/mockups/</code>.</p></div></div></header>\n'
		f'<nav class="toc">{nav}</nav>\n<main class="prose">\n{content}\n</main>\n</body>\n</html>\n')
	out = ROOT / "reports" / "spec.html"
	out.write_text(page_head("agentrec: product spec and control panel mockups") + body)
	if re.search(r"""(src|href)=["'](?!data:|#|https?:)""", out.read_text().split("<body", 1)[1]):
		sys.exit("reports/spec.html references a local file; it must be self-contained")
	print(f"reports/spec.html: {out.stat().st_size // 1024} KB")


def main():
	only = sys.argv[1:]
	for src in screens():
		if not only or src.stem in only:
			build_screen(src)
	if not only:
		build_index()
		build_report()


if __name__ == "__main__":
	main()
