#!/usr/bin/env node
// The recording size picker in the idle panel's SCREEN card, the idle layout around it, and the
// draw surface's mapping from screen to video pixels. Runs the UI on its browser mock in headless Chrome.
//   node scripts/check-panel.mjs [--shots dir] [ui-dir]   (default app/ui; --shots saves the idle panel at 1280×800)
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
