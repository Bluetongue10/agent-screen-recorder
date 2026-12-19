#!/usr/bin/env node
// The idle panel's SCREEN card (recording size, source picker, fallback warnings, keyboard), the capsule's
// fallback and notice text, the review header, and the draw surface's mapping from screen to video pixels.
// Runs the UI on its browser mock in headless Chrome.
//   node scripts/check-panel.mjs [--shots dir] [ui-dir]   (default app/ui; --shots saves a screenshot per scenario)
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

	// Source picker. Each check reads what the user sees, where focus is, or what reached set_settings.
	const shot = (name) => (opts.shots ? screenshot(join(opts.shots, name)) : null);
	const mock = (expr) => evaluate(`import("./mock.js").then((m) => ${expr})`);
	const savedSources = () => mock(`m.calls.filter((c) => c.cmd === "set_settings").map((c) => c.args.settings.source)`);
	const discoveries = () => mock(`m.calls.filter((c) => c.cmd === "list_sources").length`);
	const settle = () => evaluate("new Promise((r) => setTimeout(() => r(true), 60))");
	const click = (sel) => evaluate(`(() => { const el = document.querySelector(${JSON.stringify(sel)}); el?.click(); return !!el; })()`);
	const KEY = { Enter: ["Enter", 13, "\r"], Space: [" ", 32, " "], Escape: ["Escape", 27], Tab: ["Tab", 9], ArrowDown: ["ArrowDown", 40], ArrowUp: ["ArrowUp", 38], Home: ["Home", 36], End: ["End", 35] };
	const press = async (name) => {
		const [key, code, text] = KEY[name];
		await send("Input.dispatchKeyEvent", { type: "keyDown", key, code: name === "Space" ? "Space" : name, windowsVirtualKeyCode: code, ...(text ? { text } : {}) });
		await send("Input.dispatchKeyEvent", { type: "keyUp", key, code: name === "Space" ? "Space" : name, windowsVirtualKeyCode: code });
		await settle();
	};
	const seen = () => evaluate(`(() => {
		const c = ${screenCard};
		const pop = document.querySelector(".source-pop");
		const a = document.activeElement;
		const visible = (el) => !!el && !el.closest("[hidden]") && el.getClientRects().length > 0;
		const text = (el) => (visible(el) ? el.innerText.trim() : null);
		return {
			badge: c.querySelector(".lab .tag").textContent,
			info: c.innerText,
			pick: c.querySelector(".source-pick").innerText.trim().split("\\n")[0],
			tab: c.querySelector('[data-source-kind][aria-selected="true"]')?.textContent.trim(),
			summary: document.querySelector(".note-src").textContent,
			open: visible(pop),
			rows: pop ? [...pop.querySelectorAll("[data-pick-window], [data-pick-display]")].filter(visible).map((r) => r.dataset.pickWindow ?? r.dataset.pickDisplay) : [],
			empty: text(pop?.querySelector(".source-empty")),
			notes: visible(pop) && pop.innerText.includes("xprop") ? pop.innerText.split("\\n").find((t) => t.includes("xprop")) : null,
			scroll: pop?.querySelector(".source-list")?.scrollTop ?? 0,
			focus: a.dataset.pickWindow ?? a.dataset.pickDisplay ?? a.dataset.act ?? a.dataset.sourceKind ?? a.tagName,
			focusSelected: a.getAttribute("aria-selected"),
			focusInPop: !!pop?.contains(a),
		};
	})()`);
	const gone = (v, sentence) => v.info.includes(sentence);
	const MAIN = "Built-in Retina Display";

	// 1. A saved display or window that is gone says so, keeps its saved name, and says what records instead.
	await open("index.html?phase=idle&sel=gonedisp", PANEL);
	let v = await seen();
	check(gone(v, `Display "Dell U2720Q" is no longer connected; recording ${MAIN} instead.`), `gone display: the card says it is gone and what records instead (${v.info.replace(/\n/g, " | ")})`);
	check(v.badge === "will fall back" && !/main display/.test(v.info), `gone display: the badge reads "will fall back", not "main display" (${v.badge})`);
	check(v.pick === "Dell U2720Q", `gone display: the picker keeps the saved name (${v.pick})`);
	check(v.summary === `3 s countdown · ${MAIN} + mic`, `gone display: the summary names what will record (${v.summary})`);
	let lay = await layout();
	check(lay.overlaps.length === 0 && lay.outside.length === 0, `gone display at 1280×800: the warning fits the card${[...lay.overlaps, ...lay.outside].map((o) => ` [${o}]`).join("")}`);
	await shot("fix1-gone-display.png");
	await mock(`m.setSources({ displays: [{ id: "1", name: "${MAIN}", main: true, pixel_width: 2880, pixel_height: 1800 }, { id: "42", name: "Dell U2720Q", main: false, pixel_width: 2560, pixel_height: 1440 }] })`);
	await evaluate(`window.dispatchEvent(new Event("focus")), true`);
	await settle();
	v = await seen();
	check(!/no longer/.test(v.info) && v.badge === "display" && v.info.includes("Dell U2720Q"), `gone display: when it is plugged back in, the saved choice returns without a click (${v.badge}, ${v.pick})`);
	check((await savedSources()).length === 0, "gone display: nothing was saved on the user's behalf");

	await open("index.html?phase=idle&sel=gonewin", PANEL);
	v = await seen();
	check(gone(v, `Window "Zoom Meeting" is no longer open; recording ${MAIN} instead.`) && v.badge === "will fall back", `gone window: the card says it is gone and what records instead (${v.info.replace(/\n/g, " | ")})`);
	check(v.pick === "Zoom — Zoom Meeting" && v.tab === "Window", `gone window: the Window tab and the saved name stay (${v.tab}, ${v.pick})`);
	await shot("fix1-gone-window.png");
	await click('[data-source-kind="display"]');
	await click('[data-pick-display="2"]');
	v = await seen();
	check(!/no longer/.test(v.info) && v.badge === "display", `gone window: picking a display clears the warning (${v.badge})`);

	// 2. The saved source changes only when the user picks a row.
	await open("index.html?phase=idle", PANEL);
	await click('[data-source-kind="window"]');
	v = await seen();
	check(v.open && v.rows.join() === "4123,4188,4201", `clicking Window opens the window list (${v.rows})`);
	check(v.tab === "Window" && v.pick === "Choose a window…", `while browsing, the tab and picker say a window is not chosen yet (${v.tab}, ${v.pick})`);
	check((await savedSources()).length === 0, "clicking Window saves nothing");
	await press("Escape");
	v = await seen();
	check(!v.open && v.tab === "Display" && v.pick === MAIN, `closing the list without a pick goes back to the saved display (${v.tab}, ${v.pick})`);
	check((await savedSources()).length === 0, "closing the window list saves nothing");
	await click('[data-source-kind="window"]');
	await click('[data-pick-window="4201"]');
	const picked = await savedSources();
	check(picked.length === 1 && picked[0].kind === "window" && picked[0].id === "4201", `picking a row saves exactly that window (${JSON.stringify(picked)})`);
	v = await seen();
	check(v.info.includes("Terminal — zsh — cargo test") && v.info.includes("960×640 · 30 fps"), `the picked window shows in the card, never upscaled under 1080p (${v.info.replace(/\n/g, " | ")})`);
	lay = await layout();
	check(lay.overlaps.length === 0 && lay.outside.length === 0, `window mode at 1280×800: no idle blocks overlap${[...lay.overlaps, ...lay.outside].map((o) => ` [${o}]`).join("")}`);
	await shot("panel-window-selected.png");

	await open("index.html?phase=idle&src=zero", PANEL);
	await click('[data-source-kind="window"]');
	v = await seen();
	check(v.open && v.rows.length === 0 && /No open application windows/.test(v.empty ?? ""), `no windows: the list says so (${v.empty})`);
	await shot("fix2-no-windows.png");
	await evaluate("document.querySelector('.idle .head').click(), true");
	await click('[data-setting="resolution"][data-value="720p"]');
	const zeroSaved = await savedSources();
	check(zeroSaved.every((src) => src.kind === "display") && zeroSaved.every((src) => src.kind !== "window" || src.id), `no windows: the next settings click keeps the saved display, never an empty window id (${JSON.stringify(zeroSaved)})`);
	v = await seen();
	check(v.summary === `3 s countdown · ${MAIN} + mic` && v.tab === "Display", `no windows: the summary still names the display (${v.summary})`);

	// 3. Discovery reruns on a tab switch and on focus, in the idle phase only, and updates the open list in place.
	await open("index.html?phase=idle&src=many", PANEL);
	await click('[data-source-kind="window"]');
	await evaluate(`(() => { const list = document.querySelector(".source-list"); list.scrollTop = 400; document.querySelector('[data-pick-window="5012"]').focus(); document.querySelector(".idle").dataset.kept = "yes"; return true; })()`);
	const before = (await seen()).scroll;
	await mock(`m.invoke("list_sources").then((s) => m.setSources({ windows: [...s.windows, { id: "6000", app: "Figma", title: "New file", pixel_width: 1600, pixel_height: 1000 }] }))`);
	await evaluate(`window.dispatchEvent(new Event("focus")), true`);
	await settle();
	v = await seen();
	check(v.rows.length === 31 && v.rows.includes("6000"), `focus refresh: a window opened meanwhile appears in the open list (${v.rows.length} rows)`);
	check(v.open && v.scroll === before && before > 0, `focus refresh: the list stays open at the same scroll (${before} → ${v.scroll})`);
	check(v.focus === "5012", `focus refresh: focus stays on the same row (${v.focus})`);
	check(await evaluate(`document.querySelector(".idle").dataset.kept === "yes"`), "focus refresh: the idle view is updated in place, not rebuilt");
	await shot("fix3-refreshed-list.png");
	await mock(`m.invoke("list_sources").then((s) => m.setSources({ windows: [...s.windows, { id: "6001", app: "Notes", title: "Shopping", pixel_width: 1200, pixel_height: 900 }] }))`);
	await press("Escape");
	await click('[data-source-kind="display"]');
	await click('[data-source-kind="window"]');
	await settle();
	v = await seen();
	check(v.rows.includes("6001"), `switching to Window rediscovers windows (${v.rows.length} rows)`);
	await press("Escape");
	await click('[data-act="start"]');
	await settle();
	const runs = await discoveries();
	await evaluate(`window.dispatchEvent(new Event("focus")), true`);
	await settle();
	check(await discoveries() === runs && (await evaluate(`document.body.innerText.includes("Starting")`)), "focus during the countdown does not rediscover sources");

	// 4. The list opens directly under its button and inside the window, at both widths.
	for (const [w, h] of [[1280, 800], [960, 640]]) {
		await viewport(w, h);
		for (const kind of ["display", "window"]) {
			await open("index.html?phase=idle", PANEL);
			await click(kind === "display" ? '.source-pick' : '[data-source-kind="window"]');
			const r = await evaluate(`(() => {
				const b = document.querySelector(".source-pick").getBoundingClientRect(), p = document.querySelector(".source-pop").getBoundingClientRect();
				return { gap: Math.round(p.top - b.bottom), dx: Math.round(p.left - b.left), inside: p.top >= 0 && p.left >= 0 && p.bottom <= innerHeight && p.right <= innerWidth, p: [p.left, p.top, p.right, p.bottom].map(Math.round) };
			})()`);
			check(r.gap >= 0 && r.gap <= 8 && r.dx === 0, `${kind} list at ${w}×${h}: opens directly under its button (gap ${r.gap}px, offset ${r.dx}px)`);
			check(r.inside, `${kind} list at ${w}×${h}: stays inside the window (${r.p})`);
			await shot(`fix4-${kind}-list-${w}x${h}.png`);
		}
	}
	await viewport(1280, 800);

	// 5. The keyboard reaches every row and never strands focus.
	await open("index.html?phase=idle", PANEL);
	await evaluate(`document.querySelector(".source-pick").focus(), true`);
	await press("Enter");
	v = await seen();
	check(v.open && v.focus === "1" && v.focusSelected === "true", `Enter opens the list on the selected row (${v.focus})`);
	const roles = await evaluate(`[...document.querySelectorAll('.source-list')].every((l) => l.getAttribute("role") === "listbox" && [...l.children].every((c) => c.getAttribute("role") === "option" && c.hasAttribute("aria-selected")))`);
	check(roles, "every row in the listbox is an option with aria-selected");
	const walk = [];
	for (const k of ["ArrowDown", "ArrowDown", "Home", "End", "ArrowUp"]) { await press(k); walk.push((await seen()).focus); }
	check(walk.join() === "2,2,1,2,1", `Down, Down, Home, End, Up move through the rows (${walk})`);
	await press("Escape");
	v = await seen();
	check(!v.open && v.focus === "toggle-source-picker", `Escape closes the list and returns focus to the picker button (${v.focus})`);
	await press("Enter");
	await press("ArrowDown");
	await press("Space");
	v = await seen();
	const kb = await savedSources();
	check(!v.open && v.focus === "toggle-source-picker" && kb.at(-1)?.id === "2", `Space picks the focused row, saves it and returns focus to the picker button (${JSON.stringify(kb.at(-1))}, ${v.focus})`);
	await press("Enter");
	await press("Tab");
	v = await seen();
	check(!v.open && !v.focusInPop && v.focus !== "BODY", `Tab leaves the list, closes it and lands on the next control (${v.focus})`);
	await evaluate(`document.querySelector('[data-source-kind="window"]').focus(), true`);
	await press("Space");
	v = await seen();
	check(v.open && v.focus === "4123", `Space on the Window tab opens the window list on its first row (${v.focus})`);
	await shot("fix5-keyboard-focus.png");

	// 6. Discovery notes show in the list, and with no windows they explain why.
	await open("index.html?phase=idle&src=zero&notes", PANEL);
	await click('[data-source-kind="window"]');
	v = await seen();
	check(v.notes === "Windows cannot be listed because xprop is not installed." && v.empty !== null, `discovery notes show under the empty list (${v.notes})`);
	await shot("fix6-notes.png");

	// Window titles come from other apps: they render as text.
	await open("index.html?phase=idle&src=long", PANEL);
	await click('[data-source-kind="window"]');
	check(await evaluate(`!window.pwned && !document.querySelector(".source-pop img") && document.querySelector('[data-pick-window="7004"]').innerText.includes("<img")`), "a window title with markup shows as text");

	// 9. Region looks unavailable at rest and does nothing.
	await open("index.html?phase=idle", PANEL);
	const region = await evaluate(`(() => {
		const tabs = [...${screenCard}.querySelectorAll('[role="tablist"] > *')];
		const region = tabs.find((el) => el.innerText.includes("Region")), win = tabs.find((el) => el.innerText.includes("Window"));
		const lum = (el) => { const [r, g, b] = getComputedStyle(el).color.match(/[\\d.]+/g).map(Number); return 0.2126 * r + 0.7152 * g + 0.0722 * b; };
		region.click();
		return { text: region.innerText.replace(/\\s+/g, " ").trim(), lighter: lum(region) - lum(win), disabled: region.getAttribute("aria-disabled"), opened: !!document.querySelector(".source-pop:not([hidden])") };
	})()`);
	check(/n\/a/.test(region.text) && region.lighter > 65 && region.disabled === "true", `Region reads "${region.text}", is visibly fainter than Window (+${Math.round(region.lighter)}) and is marked disabled`);
	check(!region.opened && (await savedSources()).length === 0, "clicking Region opens nothing and saves nothing");

	// 7. The capsule says in words when it fell back, and shows notices.
	await viewport(760, 64);
	const capsule = () => evaluate(`(() => {
		const a = document.querySelector("#cap .alert"), c = document.getElementById("cap").getBoundingClientRect();
		if (!a) return null;
		const r = a.getBoundingClientRect();
		return { text: a.innerText, whole: a.scrollWidth <= a.clientWidth, inside: r.top >= c.top && r.bottom <= c.bottom && r.left >= c.left && r.right <= c.right, img: !!document.querySelector("#cap img:not(.logo)") };
	})()`);
	const CAP = `!!document.querySelector("#controls > *")`;
	for (const [q, want, name] of [
		["phase=countdown&sel=gonedisp", `Display "Dell U2720Q" is no longer connected; recording ${MAIN} instead.`, "countdown"],
		["phase=recording&sel=gonedisp", `Display "Dell U2720Q" is no longer connected; recording ${MAIN} instead.`, "recording"],
		["phase=recording&mode=meeting&nocall&sel=gonewin", `Window "Zoom Meeting" is no longer open; recording ${MAIN} instead.`, "meeting"],
		[`phase=recording&notice=${encodeURIComponent("<img src=x onerror=window.pwned=1>Could not open draw: no overlay window")}`, "<img src=x onerror=window.pwned=1>Could not open draw: no overlay window", "notice"],
	]) {
		await open(`capsule.html?${q}`, CAP);
		const c = await capsule();
		check(c?.text === want && c.whole && c.inside && !c.img, `capsule ${name}: shows "${c?.text}" in full inside 760×64`);
		await shot(`fix7-capsule-${name}.png`);
	}
	await open("capsule.html?phase=recording", CAP);
	check((await capsule()) === null, "capsule: nothing extra shows when the source is found and there is no notice");

	// 8. A long source name in the review header ends in an ellipsis inside the page.
	for (const [w, h] of [[1280, 800], [960, 640]]) {
		await viewport(w, h);
		await open("index.html?phase=review&longsrc", `!!document.querySelector(".meta .tag")`);
		const t = await evaluate(`(() => {
			const tag = [...document.querySelectorAll(".meta .tag")].find((el) => el.innerText.startsWith("Google Chrome")), m = document.querySelector("main");
			return { right: Math.round(tag.getBoundingClientRect().right), edge: Math.round(m.getBoundingClientRect().right), sideways: m.scrollWidth > m.clientWidth, title: tag.title };
		})()`);
		check(t.right <= t.edge && !t.sideways, `review at ${w}×${h}: the source tag ends at x=${t.right}, inside the page (${t.edge}), with no sideways scroll`);
		check(t.title.startsWith("Google Chrome — Pull request #4821") && t.title.endsWith("GitHub"), "review: hovering the tag shows the full source name");
		await shot(`fix8-review-${w}x${h}.png`);
	}
	await viewport(1280, 800);

	await open("index.html?phase=idle", PANEL);
	await click('[data-act="refresh-sources"]');
	await waitFor(`document.querySelector(".toast")?.textContent.includes("Sources refreshed")`, "refresh sources toast");
	check(true, "the refresh button reloads discovered sources and confirms with a toast");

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
