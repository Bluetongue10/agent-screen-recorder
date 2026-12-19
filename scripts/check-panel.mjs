#!/usr/bin/env node
// The recording size picker in the idle panel's SCREEN card, the idle layout around it, the shortcut
// editor, and the draw surface's mapping from screen to video pixels. Runs the UI on its browser mock in headless Chrome.
//   node scripts/check-panel.mjs [--shots dir] [ui-dir]   (default app/ui; --shots saves the idle panel and shortcut editor at 1280×800)
import { join } from "node:path";
import { parseArgs } from "node:util";
import { runChecks } from "./headless.mjs";

const { values: opts, positionals } = parseArgs({ options: { shots: { type: "string" } }, allowPositionals: true });

// The mock's display is 2880×1800 pixels, so each preset scales it differently.
const MOCK_SIZE = { native: "2880×1800", "1080p": "1920×1200", "720p": "1280×800" };
const BLOCKS = ".idle .head, .modes .mode, .diagram .in, .center > :not(.glow), .diagram .col-out, .shortcuts";

await runChecks(positionals[0] ?? join(import.meta.dirname, "../app/ui"), async ({ base, check, send, evaluate, waitFor, screenshot }) => {
	await send("Page.enable");
	const viewport = (width, height) => send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false });
	const open = async (path, ready) => {
		const url = `${base}/${path}`;
		await send("Page.navigate", { url });
		await waitFor(`location.href === ${JSON.stringify(url)} && document.readyState === "complete" && ${ready}`, path);
		await evaluate("document.fonts.ready.then(() => true)");
	};
	const PANEL = `!!document.querySelector(".diagram .in")`;
	const DRAW = `!!document.querySelector("#toolbar .on") && document.getElementById("shot").complete`;

	const screenCard = `[...document.querySelectorAll(".diagram .in")].find((c) => c.querySelector(".label")?.textContent === "Screen")`;
	const picker = () => evaluate(`(() => {
		const card = ${screenCard};
		const buttons = [...card.querySelectorAll("button[aria-pressed]")];
		return {
			labels: buttons.map((b) => b.textContent),
			pressed: buttons.filter((b) => b.getAttribute("aria-pressed") === "true").map((b) => b.textContent),
			dims: card.querySelector(".dims")?.textContent,
		};
	})()`);
	const layout = () => evaluate(`(() => {
		const diagram = document.querySelector(".diagram");
		const named = (el) => el.querySelector(".label")?.textContent || el.className;
		const blocks = [...document.querySelectorAll(${JSON.stringify(BLOCKS)})].map((el) => ({ name: named(el), r: el.getBoundingClientRect() }));
		const hit = (a, b) => a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;
		const d = diagram.getBoundingClientRect();
		const cards = [...diagram.querySelectorAll(".in")];
		const lines = [...diagram.querySelectorAll("svg.lines path")].slice(0, cards.length).map((p) => p.getPointAtLength(0));
		return {
			overlaps: blocks.flatMap((a, i) => blocks.slice(i + 1).filter((b) => hit(a.r, b.r)).map((b) => a.name + " / " + b.name)),
			outside: cards.filter((c) => { const r = c.getBoundingClientRect(); return r.top < d.top || r.bottom > d.bottom || r.left < d.left || r.right > d.right; }).map(named),
			missed: cards.filter((c, i) => !(lines[i].x === c.offsetLeft + c.offsetWidth && lines[i].y > c.offsetTop && lines[i].y < c.offsetTop + c.offsetHeight)).map(named),
		};
	})()`);

	await viewport(1280, 800);
	for (const mode of ["walkthrough", "meeting"]) {
		await open(`index.html?phase=idle&mode=${mode}`, PANEL);
		const p = await picker();
		check(p.labels.join(" ") === "Native 1080p 720p", `${mode}: the SCREEN card offers Native, 1080p and 720p (${p.labels.join(", ")})`);
		check(p.pressed.length === 1 && p.pressed[0] === "1080p", `${mode}: exactly one size is pressed and it is 1080p (${p.pressed.join(", ")})`);
		check(p.dims === `${MOCK_SIZE["1080p"]} · 30 fps`, `${mode}: the dims line shows the 1080p output size (${p.dims})`);
		const l = await layout();
		check(l.overlaps.length === 0, `${mode} at 1280×800: no idle blocks overlap${l.overlaps.map((o) => ` [${o}]`).join("")}`);
		check(l.outside.length === 0, `${mode} at 1280×800: every input card stays inside the diagram${l.outside.map((o) => ` [${o}]`).join("")}`);
		check(l.missed.length === 0, `${mode} at 1280×800: each connector starts on its card's right edge${l.missed.map((o) => ` [${o}]`).join("")}`);
	}

	await open("index.html?phase=idle", PANEL);
	if (opts.shots) await screenshot(join(opts.shots, "panel-resolution-default.png"));
	await evaluate(`${screenCard}.querySelector('button[data-value="720p"]').click(), true`);
	const p = await picker();
	check(p.pressed.length === 1 && p.pressed[0] === "720p", `clicking 720p presses it alone (${p.pressed.join(", ")})`);
	check(p.dims === `${MOCK_SIZE["720p"]} · 30 fps`, `the dims line shows the 720p output size at once (${p.dims})`);
	const saved = await evaluate(`import("./api.js").then((api) => api.invoke("get_setup")).then((s) => s.settings.resolution)`);
	check(saved === "720p", `the choice is saved through set_settings (${saved})`);
	const l = await layout();
	check(l.overlaps.length === 0 && l.outside.length === 0, `720p at 1280×800: the layout still fits${[...l.overlaps, ...l.outside].map((o) => ` [${o}]`).join("")}`);
	if (opts.shots) await screenshot(join(opts.shots, "panel-resolution-720p.png"));

	const bar = () => evaluate(`[...document.querySelectorAll(".shortcuts .sets :is(.kbd, .plus)")].map((el) => el.textContent).join(" ")`);
	const labels = () => evaluate(`[...document.querySelectorAll(".shortcuts .pair")].map((p) => p.textContent).join(", ")`);
	const field = (action) => evaluate(`document.getElementById("key-${action}").value`);
	const record = (action) => evaluate(`document.getElementById("key-${action}").parentElement.querySelector("[data-record]").click(), true`);
	const act = (name) => evaluate(`document.querySelector('#modal [data-act="${name}"]').click(), true`);
	const dialogOpen = () => evaluate(`document.getElementById("modal").classList.contains("open")`);
	const MOD = { Alt: [1, "AltLeft", 18], Control: [2, "ControlLeft", 17], Meta: [4, "MetaLeft", 91], Shift: [8, "ShiftLeft", 16] };
	const press = async (mods, key, code, windowsVirtualKeyCode) => {
		let modifiers = 0;
		const send1 = (type, k, c, vk) => send("Input.dispatchKeyEvent", { type, key: k, code: c, windowsVirtualKeyCode: vk, modifiers });
		for (const m of mods) { modifiers |= MOD[m][0]; await send1("rawKeyDown", m, MOD[m][1], MOD[m][2]); }
		if (key) { await send1("rawKeyDown", key, code, windowsVirtualKeyCode); await send1("keyUp", key, code, windowsVirtualKeyCode); }
		return async () => { for (const m of mods) { modifiers &= ~MOD[m][0]; await send1("keyUp", m, MOD[m][1], MOD[m][2]); } };
	};
	const openEditor = () => evaluate(`document.querySelector('.shortcuts [data-act="shortcuts"]').click(), true`);

	await open("index.html?phase=idle", PANEL);
	check(await bar() === "Ctrl Alt Shift + Space D P M T A", `the Shortcuts bar shows the defaults behind one chord (${await bar()})`);
	await openEditor();
	check(await field("draw") === "Ctrl+Alt+Shift+D", `the editor opens with the current shortcut in each field (${await field("draw")})`);
	await record("draw");
	let release = await press(["Control", "Alt"]);
	check(await field("draw") === "Ctrl+Alt+…", `recording shows the modifiers as they go down (${await field("draw")})`);
	await release();
	release = await press(["Control", "Alt"], "k", "KeyK", 75);
	await release();
	check(await field("draw") === "Ctrl+Alt+K", `pressing Ctrl+Alt+K records it (${await field("draw")})`);
	check(await evaluate(`JSON.stringify(window.holds)`) === "[true,false]", `the global shortcuts are off only while recording (${await evaluate("JSON.stringify(window.holds)")})`);
	await record("mark");
	release = await press([], "Escape", "Escape", 27);
	check(await field("mark") === "Ctrl+Alt+Shift+M" && await dialogOpen(), `Esc stops recording, keeps the old shortcut and leaves the editor open (${await field("mark")})`);
	await record("mark");
	await record("pause");
	release = await press(["Control"], "a", "KeyQ", 65);
	await release();
	check(await field("mark") === "Ctrl+Alt+Shift+M" && await field("pause") === "Ctrl+A", `recording another action drops the first, and a letter is the one the key types (${await field("mark")}, ${await field("pause")})`);
	await evaluate(`document.getElementById("key-mark").value = "Ctrl+Alt+K", true`);
	if (opts.shots) await screenshot(join(opts.shots, "shortcuts-editor.png"));
	await act("save");
	await waitFor(`document.getElementById("why-mark")?.textContent !== ""`, "the refusal");
	const why = await evaluate(`[...document.querySelectorAll(".why")].map((w) => w.textContent).filter(Boolean).join(" | ")`);
	check(why === "Ctrl+Alt+K is already used for draw." && await dialogOpen(), `a refused shortcut is explained under its row and the editor stays open (${why})`);
	if (opts.shots) await screenshot(join(opts.shots, "shortcuts-refused.png"));
	await evaluate(`document.getElementById("key-mark").value = "F9", true`);
	await act("save");
	await waitFor(`!document.getElementById("modal").classList.contains("open")`, "the editor to close");
	check(await bar() === "Ctrl Alt Shift + Space T A Ctrl Alt + K Ctrl + A F9", `saving regroups the bar at once (${await bar()})`);
	const hint = await evaluate(`document.querySelector(".center .note").textContent`);
	check(hint.includes("draw any time with Ctrl Alt K"), `the draw hint follows the new shortcut (${hint})`);
	let fit = await layout();
	check(fit.overlaps.length === 0, `the regrouped bar overlaps nothing${fit.overlaps.map((o) => ` [${o}]`).join("")}`);
	if (opts.shots) await screenshot(join(opts.shots, "shortcuts-custom.png"));
	await openEditor();
	await evaluate(`document.querySelector("#modal [data-reset]").click(), true`);
	check(await field("mark") === "Ctrl+Alt+Shift+M" && await bar() !== "Ctrl Alt Shift + Space D P M T A", "Reset to defaults fills the fields and waits for Save");
	await act("save");
	await waitFor(`!document.getElementById("modal").classList.contains("open")`, "the editor to close");
	check(await bar() === "Ctrl Alt Shift + Space D P M T A", `saving the defaults restores the bar (${await bar()})`);

	await open("index.html?phase=idle&mode=meeting&taken=panel", PANEL);
	check((await labels()).endsWith("Apanel · not working"), `a shortcut another app holds is marked in the bar (${await labels()})`);
	await openEditor();
	check((await evaluate(`document.getElementById("why-panel").textContent`)).includes("not available"), "and the editor says why");
	const six = { toggle: "Ctrl+Alt+Shift+Space", draw: "Ctrl+Alt+D", pause: "Ctrl+Shift+P", mark: "Alt+Shift+M", overlay: "Ctrl+T", panel: "Super+A" };
	await evaluate(`import("./api.js").then((api) => api.invoke("set_shortcuts", { shortcuts: ${JSON.stringify(six)} })).then(() => true)`);
	await act("cancel");
	fit = await layout();
	check(fit.overlaps.length === 0, `six different modifier sets still fit at 1280×800${fit.overlaps.map((o) => ` [${o}]`).join("")}`);
	if (opts.shots) await screenshot(join(opts.shots, "shortcuts-six-sets.png"));

	const { userAgent } = await send("Browser.getVersion");
	await send("Emulation.setUserAgentOverride", { userAgent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)" });
	await open("index.html?phase=idle", PANEL);
	check(await bar() === "⌃ ⌥ ⇧ + Space D P M T A", `macos: the bar uses the Mac symbols (${await bar()})`);
	await openEditor();
	await record("toggle");
	release = await press(["Alt", "Meta"], "®", "KeyR", 82);
	await release();
	check(await field("toggle") === "⌥⌘R", `macos: Option+Command+R records as ⌥⌘R, not the symbol it types (${await field("toggle")})`);
	if (opts.shots) await screenshot(join(opts.shots, "shortcuts-editor-macos.png"));
	await open("overlay.html", `!!document.querySelector("#keys .kbd")`);
	check(await evaluate(`document.getElementById("keys").textContent`) === "⌃⌥⇧T", "macos: the transcript window shows its shortcut with the Mac symbols");
	await send("Emulation.setUserAgentOverride", { userAgent });
	await open("overlay.html", `!!document.querySelector("#keys .kbd")`);
	await evaluate(`import("./api.js").then((api) => api.invoke("set_shortcuts", { shortcuts: ${JSON.stringify(six)} })).then(() => true)`);
	const tip = await evaluate(`document.getElementById("keys").textContent + " / " + document.getElementById("hide").title`);
	check(tip === "CtrlT / Hide (Ctrl+T)", `the transcript window follows a change while it is open (${tip})`);

	await viewport(960, 640);
	for (const mode of ["walkthrough", "meeting"]) {
		await open(`index.html?phase=idle&mode=${mode}`, PANEL);
		const l = await layout();
		check(l.overlaps.length === 0, `${mode} at 960×640: no idle blocks overlap in the narrow reflow${l.overlaps.map((o) => ` [${o}]`).join("")}`);
	}

	await viewport(1280, 800);
	const surface = () => evaluate(`(() => {
		const c = document.getElementById("ink"), shot = document.getElementById("shot");
		return { w: c.width, h: c.height, live: document.documentElement.classList.contains("live"), shot: shot.complete && shot.naturalWidth > 0, cover: shot.getBoundingClientRect().width === innerWidth };
	})()`);
	await open("draw.html?w=1280&h=800&shot=assets/clouds-desktop.png", DRAW);
	let s = await surface();
	check(s.w === 1280 && s.h === 800, `draw with a frozen shot: the canvas is the video size, not the shot's (${s.w}×${s.h})`);
	check(s.shot && s.cover, "draw with a frozen shot: the shot fills the window as the backdrop");
	check(!s.live, "draw with a frozen shot: the transparent live style is off");
	await open("draw.html?w=1280&h=800", DRAW);
	s = await surface();
	check(s.live && !s.shot, "draw without a shot: the surface is the transparent live overlay");

	await send("Page.addScriptToEvaluateOnNewDocument", { source: `window.sent = []; const log = console.log; console.log = (...a) => { if (a[0] === "draw_commit" || a[0] === "mark") window.sent.push(a); log(...a); };` });
	await open("draw.html?w=1920&h=1200&shot=assets/clouds-desktop.png", DRAW);
	const mouse = (type, x, y) => send("Input.dispatchMouseEvent", { type, x, y, button: "left", buttons: type === "mouseReleased" ? 0 : 1, clickCount: 1 });
	await mouse("mousePressed", 128, 80);
	await mouse("mouseMoved", 448, 320);
	await mouse("mouseReleased", 448, 320);
	await send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 640, y: 400 });
	await send("Input.dispatchKeyEvent", { type: "keyDown", key: "m", code: "KeyM", text: "m", windowsVirtualKeyCode: 77 });
	await waitFor(`window.sent.length >= 2`, "the box and the mark to be sent");
	const [[, box], [, at]] = await evaluate("window.sent");
	check(JSON.stringify(box.bbox) === "[192,120,480,360]", `a box dragged from 128,80 to 448,320 on a 1280×800 window lands at video pixels 192,120 size 480×360 in a 1920×1200 video (${box.bbox})`);
	check(JSON.stringify(at) === "[960,600]", `a mark at window point 640,400 lands at video pixel 960,600 (${at})`);
	const pin = await evaluate(`document.querySelector(".pin")?.style.left`);
	check(pin === "640px", `the mark's pin shows where the pointer was (${pin})`);
});
