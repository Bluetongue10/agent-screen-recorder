#!/usr/bin/env node
// Window controls follow the host OS: left in macOS order on macOS, right everywhere else.
// Renders the panel in headless Chrome under each OS's user agent and checks the titlebar layout.
//   node scripts/check-titlebar.mjs [ui-dir]   (default app/ui; CHROME overrides the browser)
import { createServer } from "node:http";
import { readFile, mkdtemp, rm } from "node:fs/promises";
import { existsSync } from "node:fs";
import { spawn } from "node:child_process";
import { tmpdir } from "node:os";
import { join, extname, resolve, sep } from "node:path";

const root = resolve(process.argv[2] ?? join(import.meta.dirname, "../app/ui"));
const MAC_CHROME = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const chromeBin = process.env.CHROME ?? (existsSync(MAC_CHROME) ? MAC_CHROME : "google-chrome");
const UA = {
	macos: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)",
	linux: "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko)",
	windows: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0",
};
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".png": "image/png", ".woff2": "font/woff2", ".json": "application/json" };

const server = createServer(async (req, res) => {
	const file = resolve(root, "." + decodeURIComponent(new URL(req.url, "http://x").pathname));
	if (!file.startsWith(root + sep)) return res.writeHead(403).end();
	try {
		const body = await readFile(file);
		res.writeHead(200, { "content-type": TYPES[extname(file)] ?? "application/octet-stream" }).end(body);
	} catch {
		res.writeHead(404).end();
	}
});
await new Promise((ok) => server.listen(0, "127.0.0.1", ok));
const base = `http://127.0.0.1:${server.address().port}`;

const profile = await mkdtemp(join(tmpdir(), "check-titlebar-"));
const chrome = spawn(chromeBin, ["--headless=new", "--no-sandbox", "--disable-gpu", "--hide-scrollbars", "--no-first-run", `--user-data-dir=${profile}`, "--remote-debugging-port=0", "about:blank"], { stdio: "ignore" });
chrome.on("error", (e) => { console.error(`cannot start ${chromeBin}: ${e.message}`); process.exit(2); });

let failed = 0;
function check(ok, what) {
	console.log(`${ok ? "PASS" : "FAIL"} ${what}`);
	if (!ok) failed++;
}

try {
	const portFile = join(profile, "DevToolsActivePort");
	for (let i = 0; !existsSync(portFile); i++) {
		if (i > 100) throw new Error("Chrome did not open a debugging port");
		await new Promise((r) => setTimeout(r, 100));
	}
	const port = (await readFile(portFile, "utf8")).split("\n")[0];
	const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
	const ws = new WebSocket(targets.find((t) => t.type === "page").webSocketDebuggerUrl);
	await new Promise((ok, bad) => { ws.onopen = ok; ws.onerror = bad; });
	let id = 0;
	const pending = new Map();
	ws.onmessage = (m) => {
		const msg = JSON.parse(m.data);
		if (!pending.has(msg.id)) return;
		const { ok, bad } = pending.get(msg.id);
		pending.delete(msg.id);
		msg.error ? bad(new Error(msg.error.message)) : ok(msg.result);
	};
	const send = (method, params = {}) => new Promise((ok, bad) => { pending.set(++id, { ok, bad }); ws.send(JSON.stringify({ id, method, params })); });
	const evaluate = async (expression) => {
		const { result, exceptionDetails } = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
		if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
		return result.value;
	};
	const waitFor = async (expression, what) => {
		for (let i = 0; i < 100; i++) {
			if (await evaluate(expression)) return;
			await new Promise((r) => setTimeout(r, 100));
		}
		throw new Error(`timed out waiting for ${what}`);
	};
	const rect = (sel) => `(() => { const r = document.querySelector(${JSON.stringify(sel)})?.getBoundingClientRect(); return r && { left: r.left, right: r.right }; })()`;

	await send("Emulation.setDeviceMetricsOverride", { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });

	async function load(os) {
		await send("Emulation.setUserAgentOverride", { userAgent: UA[os] });
		await send("Page.navigate", { url: `${base}/index.html?phase=idle` });
		await waitFor(`document.readyState === "complete" && document.querySelector(".app > .titlebar #engine")?.textContent.length > 0`, `the ${os} titlebar`);
		await evaluate("document.fonts.ready.then(() => true)");
		return evaluate(`(() => {
			const bar = document.querySelector(".app > .titlebar");
			const box = (el) => { const r = el.getBoundingClientRect(); return { left: r.left, right: r.right }; };
			const items = [...bar.children].filter((el) => !el.classList.contains("grow") && el.getBoundingClientRect().width > 0).map((el) => ({ name: el.id || el.className || el.textContent, ...box(el) }));
			const win = (w) => box(bar.querySelector('[data-win="' + w + '"]'));
			return { bar: box(bar), items, logo: box(bar.querySelector(".logo")), engine: box(bar.querySelector("#engine")), ctl: box(bar.querySelector(".winctl")), close: win("close"), minimize: win("minimize"), maximize: win("maximize") };
		})()`);
	}

	async function dialog() {
		await evaluate(`document.querySelector('aside [data-act="import"]').click(), true`);
		await waitFor(`!!document.querySelector("#modal .titlebar .ctl")`, "the import dialog");
		return {
			ctl: await evaluate(rect("#modal .titlebar .ctl")),
			title: await evaluate(rect("#modal .titlebar > span:first-child")),
		};
	}

	const overlaps = (items) => items.flatMap((a, i) => items.slice(i + 1).filter((b) => a.left < b.right && b.left < a.right).map((b) => `${a.name} / ${b.name}`));
	const leftmost = (t) => t.items.reduce((a, b) => (b.left < a.left ? b : a));
	const rightmost = (t) => t.items.reduce((a, b) => (b.right > a.right ? b : a));

	const linux = await load("linux");
	for (const [os, t] of [["linux", linux], ["windows", await load("windows")]]) {
		check(leftmost(t).left === t.logo.left, `${os}: the logo is the leftmost titlebar item`);
		check(t.minimize.right <= t.maximize.left && t.maximize.right <= t.close.left, `${os}: controls read minimize, maximize, close from left to right`);
		check(rightmost(t).right === t.ctl.right, `${os}: the window controls are the rightmost titlebar item`);
		check(overlaps(t.items).length === 0, `${os}: no titlebar items overlap${overlaps(t.items).map((o) => " " + o)}`);
		const d = await dialog();
		check(d.ctl.left >= d.title.right, `${os}: the dialog close box sits right of its title`);
	}

	const mac = await load("macos");
	check(mac.close.right <= mac.minimize.left && mac.minimize.right <= mac.maximize.left, "macos: controls read close, minimize, maximize from left to right");
	check(mac.ctl.right <= mac.logo.left, "macos: the window controls sit left of the logo");
	check(leftmost(mac).left === mac.ctl.left, "macos: the window controls are the leftmost titlebar item");
	check(mac.ctl.left - mac.bar.left === linux.bar.right - linux.ctl.right, `macos: the controls are inset from the left edge as far as Linux insets them from the right (${mac.ctl.left - mac.bar.left}px vs ${linux.bar.right - linux.ctl.right}px)`);
	check(mac.logo.left - mac.ctl.right === linux.ctl.left - linux.engine.right, `macos: the controls-to-logo gap matches the Linux engine-to-controls gap (${mac.logo.left - mac.ctl.right}px vs ${linux.ctl.left - linux.engine.right}px)`);
	check(rightmost(mac).right === mac.engine.right, "macos: the engine status is the rightmost titlebar item");
	check(mac.bar.right - mac.engine.right === linux.logo.left - linux.bar.left, `macos: the engine status is inset from the right edge as far as the Linux logo is from the left (${mac.bar.right - mac.engine.right}px vs ${linux.logo.left - linux.bar.left}px)`);
	check(overlaps(mac.items).length === 0, `macos: no titlebar items overlap${overlaps(mac.items).map((o) => " " + o)}`);
	const d = await dialog();
	check(d.ctl.right <= d.title.left, "macos: the dialog close box sits left of its title");
	ws.close();
} catch (e) {
	check(false, e.message);
} finally {
	const exited = chrome.exitCode !== null || chrome.signalCode !== null ? null : new Promise((r) => chrome.once("exit", r));
	chrome.kill();
	server.close();
	await exited;
	await rm(profile, { recursive: true, force: true });
}
console.log(failed ? `${failed} check(s) failed` : "all checks passed");
process.exit(failed ? 1 : 0);
