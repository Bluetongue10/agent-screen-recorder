#!/usr/bin/env node
// Window controls follow the host OS: left in macOS order on macOS, right everywhere else.
// Renders the panel in headless Chrome under each OS's user agent and checks the titlebar layout.
//   node scripts/check-titlebar.mjs [ui-dir]   (default app/ui; CHROME overrides the browser)
import { join } from "node:path";
import { runChecks } from "./headless.mjs";

const UA = {
	macos: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)",
	linux: "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko)",
	windows: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0",
};

await runChecks(process.argv[2] ?? join(import.meta.dirname, "../app/ui"), async ({ base, check, send, evaluate, waitFor }) => {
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
});
