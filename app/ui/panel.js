import { updateLogo, invoke, listen, fileUrl, fmtTime, esc, meter } from "./api.js";
import { renderReview } from "./review.js";

const main = document.getElementById("main");
const modal = document.getElementById("modal");
let state = null;
let setup = null;
let library = [];
let shown = "";
let sourcePickerOpen = false;
let clock = { base: 0, at: 0, running: false };

const RECORDING = new Set(["countdown", "recording", "drawing", "paused"]);
/** Recording sizes by `Resolution` id. Their pixel sizes scale from the chosen display or window. */
const RESOLUTION = {
	native: { label: "Native", hint: "Sharpest · largest files" },
	"1080p": { label: "1080p", hint: "Sharp text · smaller files" },
	"720p": { label: "720p", hint: "Smallest files" },
};
const RESOLUTION_IDS = ["native", "1080p", "720p"];
const MAX_LONG = { native: Infinity, "1080p": 1920, "720p": 1280 };
const MODE_ICON = { meeting: "captions", walkthrough: "pen", import: "import" };
const MODE_WORD = { meeting: "meeting", walkthrough: "walkthrough", import: "imported" };

function scaleForResolution(pw, ph, id) {
	if (!pw || !ph) return { id, width: 0, height: 0 };
	const scale = Math.min(1, (MAX_LONG[id] ?? 1920) / Math.max(pw, ph));
	const even = (v) => Math.max(2, Math.round(v * scale)) & ~1;
	return { id, width: even(pw), height: even(ph) };
}

function windowLabel(w) {
	const app = (w.app || "").trim();
	const title = (w.title || "").trim();
	if (!app) return title || w.id;
	if (!title || title.toLowerCase() === app.toLowerCase()) return app;
	return `${app} — ${title}`;
}

function resolveUiSource() {
	const sel = setup?.settings?.source || { kind: "display" };
	const displays = setup?.sources?.displays || [];
	const windows = setup?.sources?.windows || [];
	const mainDisp = displays.find((d) => d.main) || displays[0] || null;
	if (sel.kind === "window") {
		const hit = windows.find((w) => w.id === sel.id) || null;
		if (hit) {
			return {
				kind: "window", id: hit.id, name: windowLabel(hit), app: hit.app, title: hit.title,
				pw: hit.pixel_width, ph: hit.pixel_height, main: false, missing: false,
			};
		}
		if (windows.length === 0) {
			return {
				kind: "window", id: sel.id || "", name: "No open windows", app: "", title: "",
				pw: mainDisp?.pixel_width ?? setup?.display?.source?.width ?? 0,
				ph: mainDisp?.pixel_height ?? setup?.display?.source?.height ?? 0,
				main: false, missing: true,
			};
		}
		const fallback = mainDisp || { id: setup?.display?.id || "", name: setup?.display?.name || "No display", main: true, pixel_width: setup?.display?.source?.width || 0, pixel_height: setup?.display?.source?.height || 0 };
		return {
			kind: "window", id: sel.id || "", name: sel.title || sel.app || "Window closed",
			app: sel.app || "", title: sel.title || "",
			pw: fallback.pixel_width, ph: fallback.pixel_height, main: false, missing: true,
		};
	}
	const hit = (sel.id ? displays.find((d) => d.id === sel.id) : null) || mainDisp;
	if (hit) {
		return {
			kind: "display", id: hit.id, name: hit.name, main: !!hit.main,
			pw: hit.pixel_width, ph: hit.pixel_height, missing: false,
		};
	}
	return {
		kind: "display", id: setup?.display?.id || "", name: setup?.display?.name || "No display",
		main: true, pw: setup?.display?.source?.width || 0, ph: setup?.display?.source?.height || 0, missing: false,
	};
}

function renderSourcePopover(isWindow, displays, windows, active) {
	const items = isWindow
		? (windows.length
			? windows.map((w) => {
				const on = active.kind === "window" && active.id === w.id;
				return `<button class="source-opt ${on ? "on" : ""}" data-pick-window="${esc(w.id)}">
					<span class="i i-window"></span>
					<span class="so-text"><span class="so-app">${esc(w.app || "Window")}</span><span class="so-title">${esc(w.title)}</span></span>
					<span class="so-dims">${w.pixel_width}×${w.pixel_height}</span>
					${on ? `<span class="i i-check so-ck"></span>` : ""}
				</button>`;
			}).join("")
			: `<div class="source-empty">No open application windows found.<br>Open a window and click Refresh.</div>`)
		: (displays.length
			? displays.map((d) => {
				const on = active.kind === "display" && active.id === d.id;
				return `<button class="source-opt ${on ? "on" : ""}" data-pick-display="${esc(d.id)}">
					<span class="i i-display"></span>
					<span class="so-text"><span class="so-name">${esc(d.name)}${d.main ? `<span class="tag mint">Main</span>` : ""}</span></span>
					<span class="so-dims">${d.pixel_width}×${d.pixel_height}</span>
					${on ? `<span class="i i-check so-ck"></span>` : ""}
				</button>`;
			}).join("")
			: `<div class="source-empty">No displays detected.</div>`);
	return `<div class="card source-pop" role="listbox" aria-label="${isWindow ? "Open windows" : "Connected displays"}">
		<div class="source-pop-hd">
			<span class="label">${isWindow ? `Windows (${windows.length})` : `Displays (${displays.length})`}</span>
			<button class="rbtn" data-act="refresh-sources">Refresh</button>
		</div>
		<div class="source-list">${items}</div>
	</div>`;
}

const call = (cmd, args) => invoke(cmd, args).catch((err) => { toast({ text: `${cmd} failed`, detail: String(err), bad: true }); throw err; });

export function toast({ text, detail, bad }) {
	const el = document.createElement("div");
	el.className = "toast";
	el.innerHTML = `<span class="ok" style="${bad ? "background:var(--rec);color:#fff" : ""}"><span class="i ${bad ? "i-close" : "i-check"}"></span></span>${esc(text)}${detail ? `<em>· ${esc(detail)}</em>` : ""}`;
	document.getElementById("toasts").appendChild(el);
	setTimeout(() => el.remove(), 2600);
}

export function openDialog({ title, body, actions, onAction }) {
	modal.innerHTML = `<div class="retro"><div class="titlebar"><span>${esc(title)}</span><span class="grow"></span><span class="ctl"><i data-act="cancel"></i></span></div>
		<div class="body">${body}</div>
		<div class="actions">${actions.map((a) => `<button class="rbtn ${a.def ? "def" : ""}" data-act="${a.act}">${esc(a.label)}</button>`).join("")}</div></div>`;
	modal.classList.add("open");
	const close = () => { modal.classList.remove("open"); modal.innerHTML = ""; };
	modal.onclick = async (e) => {
		const act = e.target.closest("[data-act]")?.dataset.act;
		if (!act) return;
		if (act === "cancel") return close();
		const values = Object.fromEntries([...modal.querySelectorAll("input[name]")].map((i) => [i.name, i.value.trim()]));
		for (const b of modal.querySelectorAll("button")) b.disabled = true;
		try { await onAction(act, values); close(); } catch { for (const b of modal.querySelectorAll("button")) b.disabled = false; }
	};
	modal.onkeydown = (e) => { if (e.key === "Escape") close(); if (e.key === "Enter") modal.querySelector(".rbtn.def")?.click(); };
	modal.querySelector("input")?.focus();
}

function importDialog() {
	openDialog({
		title: "showtell · import",
		body: `Make a bundle from a recording you already have. Either field may be empty.
			<label class="rlabel">Video file<input class="rfield" name="video" placeholder="/path/to/call.mp4"></label>
			<label class="rlabel">Transcript (.vtt, .srt, .txt)<input class="rfield" name="transcript" placeholder="/path/to/call.zoom.vtt"></label>`,
		actions: [{ act: "cancel", label: "Cancel" }, { act: "import", label: "Import", def: true }],
		onAction: async (_, v) => {
			const path = await call("import_media", { video: v.video || null, transcript: v.transcript || null });
			await call("open_bundle", { path });
			refreshLibrary();
		},
	});
}

async function refreshLibrary() {
	library = await invoke("list_library").catch(() => []);
	renderLibrary();
}

function thumbArt(item) {
	if (item.thumb) return `<div class="th"><img src="${esc(fileUrl(item.thumb))}" alt=""></div>`;
	if (item.mode !== "walkthrough") return `<div class="th meet"><i style="left:4px;background:var(--spk-a)"></i><i style="left:17px;background:var(--spk-b)"></i><i style="left:30px;background:var(--mint)"></i><i style="left:4px;top:16px;width:38px;height:9px;background:#3A3E44"></i></div>`;
	return `<div class="th clouds"><div style="position:absolute;left:8px;top:6px;width:30px;height:18px;background:#fff;border:1px solid var(--ink)"></div></div>`;
}

function renderLibrary() {
	document.getElementById("lib-count").textContent = library.length;
	const active = state?.phase === "review" ? state.review_path : null;
	document.getElementById("library").innerHTML = library.length ? library.map((it) => `
		<button class="rec-item ${it.path === active ? "on" : ""}" data-path="${esc(it.path)}">
			${thumbArt(it)}
			<div><div class="tt">${esc(it.title)}</div><div class="mt"><span class="i i-${MODE_ICON[it.mode] || "pen"}"></span>${MODE_WORD[it.mode] || esc(it.mode)} · ${fmtTime(it.duration_ms)}</div></div>
		</button>`).join("") : `<div class="empty">No recordings yet.<br>They land in the folder below.</div>`;
}

function renderChrome() {
	if (!setup) return;
	const t = setup.transcriber;
	document.getElementById("engine").innerHTML = `<span class="${state.transcriber_ready ? "ok" : "wait"}">■</span><span style="color:#B9BDC3">transcriber ${state.transcriber_ready ? "ready" : "loading"}</span><span class="sep">·</span><span style="color:#8D9299">${esc(t.model)} · ${esc(t.backend)}</span>`;
	document.getElementById("lib-dir").textContent = setup.library_dir.replace(/^\/home\/[^/]+/, "~");
	document.getElementById("lib-dir").title = setup.library_dir;
	document.getElementById("lib-free").textContent = `${Math.round(setup.free_gb)} GB free`;
}

const kbds = (keys) => keys.map((k) => `<span class="kbd">${esc(k)}</span>`).join("");
const shortcut = (action) => setup?.shortcuts.find((s) => s.action === action)?.keys || [];

function shortcutBar() {
	const list = setup?.shortcuts || [];
	const chord = list[0]?.keys.slice(0, -1) || [];
	const shared = list.every((s) => s.keys.slice(0, -1).join("+") === chord.join("+"));
	const pairs = list.map((s) => `<span class="pair">${kbds(shared ? s.keys.slice(-1) : s.keys)}${esc(s.label)}</span>`).join("");
	return `<div class="shortcuts"><span class="label" style="color:var(--ink-3)">Shortcuts</span>
		${shared && chord.length ? `<span class="chord">${kbds(chord)}<span class="plus">+</span></span>` : ""}${pairs}
		<span class="grow" style="flex:1"></span></div>`;
}

/** macOS first run: what is missing before a recording can start, and where to turn it on. */
function missingAccess() {
	const p = setup?.permissions;
	if (!p) return [];
	const out = [];
	if (!p.ffmpeg) out.push({ name: "ffmpeg", how: "Install it with Homebrew: brew install ffmpeg. Then click Check again." });
	if (!p.screen) out.push({ name: "Screen Recording", how: "Turn on showtell in Screen Recording, then quit and reopen showtell.", pane: "screen" });
	if (p.mic !== "granted") out.push({ name: "Microphone", how: "Turn on showtell in Microphone.", pane: "mic" });
	return out;
}

function renderAccess(missing) {
	const rows = missing.map((m) => `<li><b>${esc(m.name)}.</b> ${esc(m.how)}${m.pane ? ` <button class="rbtn" data-privacy="${m.pane}">Open ${esc(m.name)} settings</button>` : ""}</li>`).join("");
	main.innerHTML = `<div class="centred">
		<div class="retro">
			<div class="titlebar"><span>showtell · first run</span><span class="grow"></span><span class="ctl"><i></i></span></div>
			<div class="body">${WARN}<div><div class="bt">showtell needs access before it can record</div><ul class="access">${rows}</ul><div class="rnote">Recording and transcription stay on this Mac.</div></div></div>
			<div class="actions"><button class="rbtn" data-act="check-access">Check again</button><button class="rbtn def" data-act="request-access">Allow access</button></div>
		</div>
	</div>`;
}

function renderIdle() {
	const missing = missingAccess();
	if (missing.length) return renderAccess(missing);
	const s = setup.settings;
	const meeting = s.mode === "meeting";
	const d = setup.display;
	const displays = setup.sources?.displays || [];
	const windows = setup.sources?.windows || [];
	const active = resolveUiSource();
	const isWindow = active.kind === "window";
	const resolutions = active.pw > 0
		? RESOLUTION_IDS.map((id) => scaleForResolution(active.pw, active.ph, id))
		: d.resolutions;
	const out = resolutions.find((r) => r.id === s.resolution) || resolutions[0];
	const native = resolutions.find((r) => r.id === "native");
	const unscaled = out.width > 0 && out !== native && out.width === native.width && out.height === native.height;
	const badge = isWindow ? (active.missing ? "will fall back" : "single window") : (active.main ? "main display" : "display");
	const badgeCls = active.missing ? "amber" : "mint";
	const pickerLabel = isWindow
		? (active.missing ? (windows.length ? "Choose a window…" : "No open windows") : active.name)
		: active.name;
	const count = isWindow ? windows.length : displays.length;
	main.innerHTML = `<div class="idle">
		<div class="head">
			<span class="pill"><span class="i i-check" style="color:var(--mint-ink)"></span>on-device <span class="dot"></span> nothing leaves this machine</span>
			<h1 class="pixel">Ready to record</h1>
			<p>Talk through the screen, draw on it, hand the bundle to your agent.</p>
		</div>
		<div class="modes">
			<button class="mode ${meeting ? "" : "on"}" data-mode="walkthrough"><div class="r"></div><div class="t"><span class="i i-pen"></span>Walkthrough</div><div class="d">Screen, your voice, drawing.</div><div class="f"><span class="tag">mic</span><span class="tag">draw</span><span class="tag">transcript after stop</span></div></button>
			<button class="mode ${meeting ? "on" : ""}" data-mode="meeting"><div class="r"></div><div class="t"><span class="i i-captions"></span>Meeting</div><div class="d">Screen, call audio, live transcript.</div><div class="f"><span class="tag">mic + system</span><span class="tag">live overlay</span><span class="tag">speakers</span></div></button>
		</div>
		<div class="diagram">
			<svg class="lines" width="952" height="520" fill="none" stroke="rgba(14,16,18,.26)" stroke-width="1">
				<path d="M292 98 C 340 98, 360 166, 418 166"/><path d="M292 248 C 340 248, 360 176, 418 176"/>
				<path d="M292 326 C 340 326, 360 186, 418 186"/><path d="M292 422 C 340 422, 360 196, 418 196"/>
				<path d="M534 166 C 590 166, 610 62, 660 62"/><path d="M534 176 C 590 176, 610 156, 660 156"/><path d="M534 186 C 590 186, 610 250, 660 250"/>
			</svg>
			<div class="in card screen" style="top:0">
				<div class="lab"><span class="label">Screen</span><span class="tag ${badgeCls}">${badge}</span></div>
				<div class="row">
					${isWindow
						? `<div class="thumb win-thumb"><div class="wt-bar"><i></i><i></i><i></i></div><div class="wt-body"></div></div>`
						: `<div class="thumb clouds"><div class="w1"></div><div class="w2"></div></div>`}
					<div class="about"><div class="name" title="${esc(active.name)}">${esc(active.name)}</div><div class="dims">${out.width}×${out.height} · ${d.fps} fps</div><div class="hint">${active.missing ? "Falls back to main display" : unscaled ? `Same as Native on this ${isWindow ? "window" : "display"}` : RESOLUTION[out.id].hint}</div></div>
				</div>
				<div class="seg" role="tablist" aria-label="Capture source">
					<button role="tab" data-source-kind="display" aria-selected="${!isWindow}"><span class="i i-display"></span>Display</button>
					<button role="tab" data-source-kind="window" aria-selected="${isWindow}"><span class="i i-window"></span>Window</button>
					<span title="Not in this build"><span class="i i-region"></span>Region</span>
				</div>
				<div class="source-bar">
					<button class="field source-pick" data-act="toggle-source-picker" aria-expanded="${sourcePickerOpen}" title="${esc(pickerLabel)}">
						<span class="i i-${isWindow ? "window" : "display"}"></span>
						<span class="grow">${esc(pickerLabel)}</span>
						<span class="source-count">${count}</span>
						<span class="chev">▾</span>
					</button>
					<button class="source-refresh" data-act="refresh-sources" title="Refresh displays and windows" aria-label="Refresh sources">↻</button>
				</div>
				<div class="seg" aria-label="Recording size">${resolutions.map((r) =>
					`<button data-setting="resolution" data-value="${r.id}" aria-pressed="${r.id === s.resolution}" title="${r.width}×${r.height}">${RESOLUTION[r.id].label}</button>`).join("")}</div>
				${sourcePickerOpen ? renderSourcePopover(isWindow, displays, windows, active) : ""}
			</div>
			<div class="in card" style="top:208px">
				<div class="lab"><span class="label">Microphone</span><div class="meter" id="mic-meter">${meter(state.levels?.mic || 0, 10, { peak: true })}</div></div>
				<div class="field"><span class="i i-mic"></span><span class="grow">${esc(setup.mic.device)}</span></div>
			</div>
			<div class="in card" style="top:296px">
				<div class="row" style="justify-content:space-between">
					<div style="min-width:0"><div class="label" style="margin-bottom:4px">System audio</div><div class="small" style="white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${s.system_audio ? esc(setup.system.device) : "Off. Meeting mode turns it on."}</div></div>
					<button class="toggle ${s.system_audio ? "on" : ""}" data-setting="system_audio" role="switch" aria-label="System audio" aria-checked="${s.system_audio}"></button>
				</div>
			</div>
			<div class="in card" style="top:366px">
				<div class="lab"><span class="label">Transcript</span><span class="tag">English · auto</span></div>
				<div class="row" style="justify-content:space-between">
					<div style="display:flex;gap:8px;align-items:center"><span class="i i-transcript"></span><span style="font-weight:550">On-device, ${s.live ? "live" : "after stop"}</span></div>
					<span class="small" style="display:flex;align-items:center;gap:6px">Live <button class="toggle ${s.live ? "on" : ""}" data-setting="live" role="switch" aria-label="Live transcript" aria-checked="${s.live}"></button></span>
				</div>
				<div class="small mono" style="font-size:10.5px;margin-top:6px">${esc(setup.transcriber.model)} · word times</div>
				${s.live ? `<div class="seg" aria-label="Transcript layout">${[["side", "Side panel"], ["caption", "Caption bar"]].map(([id, label]) =>
					`<button data-setting="overlay_layout" data-value="${id}" aria-pressed="${s.overlay_layout === id}">${label}</button>`).join("")}</div>` : ""}
			</div>
			<div class="center">
				<div class="glow"></div>
				<img class="mark" src="assets/logo.svg" alt="">
				<div class="word">showtell</div>
				<button class="btn rec" data-act="start"><span class="i i-rec"></span>Start recording</button>
				<div class="keys">${kbds(shortcut("toggle"))}</div>
				<div class="note"><span class="note-src">3 s countdown · ${esc(active.name)} + mic${s.system_audio ? " + system" : ""}</span><br>draw any time with <span style="color:var(--ink-3)">${esc(shortcut("draw").join(" "))}</span></div>
			</div>
			<div class="col-out">
				<div class="label mint">The bundle your agent reads</div>
				<div class="grid">
					<div class="out card"><div class="n"><span class="i i-transcript"></span>transcript.json</div><div class="s">Words with ms times, speaker per line</div></div>
					<div class="out card"><div class="n"><span class="i i-box"></span>annotations</div><div class="s">Ink, box, arrow, spotlight, marks</div></div>
					<div class="out card"><div class="n"><span class="i i-display"></span>frames/</div><div class="s">Up to 20 key frames with your marks</div></div>
					<div class="out card"><div class="n"><span class="i i-agent"></span>README.md</div><div class="s">What to open first, then a timeline</div></div>
					<div class="out card"><div class="n"><span class="i i-play"></span>video.mp4</div><div class="s">H.264 with mic${s.system_audio ? " and system audio" : " audio"}</div></div>
					<div class="out card new"><div class="n"><span class="i i-captions"></span>captions.vtt</div><div class="s">Subtitles for any player</div></div>
				</div>
				<div class="label" style="margin-top:16px">Copy for</div>
				<div class="agents"><span class="tag ink"><span class="i i-agent"></span>Claude Code</span><span class="tag ink"><span class="i i-agent"></span>Codex</span><span class="tag ink"><span class="i i-agent"></span>Cursor</span><span class="tag">any agent</span></div>
			</div>
		</div>
		${shortcutBar()}
	</div>`;
}

function renderRecording() {
	const paused = state.phase === "paused";
	const label = { countdown: "Starting…", recording: "Recording…", drawing: "Drawing…", paused: "Paused" }[state.phase];
	main.innerHTML = `<div class="centred">
		<span class="pill"><span class="i i-rec" style="color:${paused ? "var(--ink-amber)" : "var(--rec)"}"></span>${state.mode === "meeting" ? "meeting" : "walkthrough"} <span class="dot"></span> ${state.system_audio ? "mic + system audio" : "microphone"}</span>
		<h1 class="pixel">${label}</h1>
		<div class="recline"><span class="i i-rec recdot x2" style="color:var(--rec);${paused ? "visibility:hidden" : ""}"></span><span class="bigtime ${paused ? "paused" : ""}" id="bigtime">${state.phase === "countdown" ? state.countdown : fmtTime(state.elapsed_ms)}</span></div>
		<div style="display:flex;gap:8px">
			${state.phase === "countdown" ? `<button class="btn ghost" data-act="stop">Cancel</button>` : `<button class="btn ghost" data-act="pause"><span class="i i-${paused ? "play" : "pause"}"></span>${paused ? "Resume" : "Pause"}</button>
			<button class="btn rec" data-act="stop"><span class="i i-stop"></span>Stop and save</button>`}
		</div>
		<div class="sub">${kbds(shortcut("toggle"))} stops from anywhere</div>
	</div>`;
}

function renderProcessing() {
	const p = state.processing;
	if (!p) { main.innerHTML = `<div class="centred"><h1 class="pixel">Processing…</h1></div>`; return; }
	const pct = Math.round((p.progress || 0) * 100);
	const segs = 24, lit = Math.round((p.progress || 0) * segs);
	const bar = Array.from({ length: segs }, (_, i) => `<i class="${i < lit - 1 ? "on" : i === lit - 1 ? "edge" : ""}"></i>`).join("");
	const steps = p.steps.map((s) => `
		<div class="step ${s.status}"><span class="st">${s.status === "done" ? `<span class="i i-check"></span>` : s.status === "failed" ? `<span class="i i-close"></span>` : ""}</span>${esc(s.name)}<span class="r">${s.status === "running" ? `${pct}%` : esc(s.detail || "")}</span></div>
		${s.status === "running" ? `<div class="bar">${bar}</div>` : ""}`).join("");
	const eta = p.eta_s == null ? "estimating…" : p.eta_s < 60 ? `about ${Math.max(1, Math.round(p.eta_s))} s left` : `about ${Math.round(p.eta_s / 60)} min left`;
	main.innerHTML = `<div class="centred">
		<h1 class="pixel">Making the bundle</h1>
		<div class="card proc">
			<div class="hd"><span class="tt">${esc(p.title)}</span><span class="tag">${p.duration_ms ? fmtTime(p.duration_ms) : "Measuring…"}</span></div>
			${steps}
			<div class="ft"><span>${eta}</span><span class="faint">${esc(setup.transcriber.model)} · ${esc(setup.transcriber.backend)}</span></div>
		</div>
		<div class="sub">Review opens when the bundle is ready.</div>
	</div>`;
}

const WARN = `<svg width="24" height="24" viewBox="0 0 12 12" shape-rendering="crispEdges" style="flex:none;margin-top:1px"><rect x="5" y="0" width="2" height="1" fill="#0E1012"/><rect x="4" y="1" width="4" height="2" fill="#0E1012"/><rect x="3" y="3" width="6" height="2" fill="#0E1012"/><rect x="2" y="5" width="8" height="2" fill="#0E1012"/><rect x="1" y="7" width="10" height="2" fill="#0E1012"/><rect x="0" y="9" width="12" height="2" fill="#0E1012"/><rect x="5" y="2" width="2" height="1" fill="#FF514D"/><rect x="4" y="3" width="4" height="2" fill="#FF514D"/><rect x="3" y="5" width="6" height="2" fill="#FF514D"/><rect x="2" y="7" width="8" height="2" fill="#FF514D"/><rect x="1" y="9" width="10" height="1" fill="#FF514D"/><rect x="5" y="4" width="2" height="3" fill="#FFFFFF"/><rect x="5" y="8" width="2" height="1" fill="#FFFFFF"/></svg>`;

function renderError() {
	const e = state.error || { step: "unknown step", message: "Something went wrong." };
	const message = e.message.startsWith("ffmpeg ") ? e.message.split(": ").at(-1) : e.message;
	main.innerHTML = `<div class="centred">
		<div class="retro err">
			<div class="titlebar"><span>showtell · ${esc(e.step)}</span><span class="grow"></span><span class="ctl"><i></i></span></div>
			<div class="body">${WARN}<div><div class="bt">${esc(e.step[0].toUpperCase() + e.step.slice(1))} failed</div><div>${esc(message)}</div>${message !== e.message ? `<details><summary>Command details</summary>${esc(e.message)}</details>` : ""}<div class="rnote">${state.can_reprocess ? "Retry processes the saved capture again." : "Check the inputs before starting a new recording."}</div></div></div>
			<div class="actions"><button class="rbtn" data-act="idle">Back</button><button class="rbtn def" data-act="${state.can_reprocess ? "retry" : "start"}">${state.can_reprocess ? "Retry" : "Try again"}</button></div>
		</div>
	</div>`;
}

function render() {
	const key = state.phase === "review" ? `review:${state.review_path}` : RECORDING.has(state.phase) ? `rec:${state.phase}` : state.phase;
	document.getElementById("caption").textContent = { review: "review", processing: "processing", error: "error" }[state.phase] || (RECORDING.has(state.phase) ? "recording" : "control panel");
	if (state.phase === "processing") { shown = key; renderProcessing(); }
	else if (key !== shown) {
		shown = key;
		if (state.phase === "idle") renderIdle();
		else if (RECORDING.has(state.phase)) renderRecording();
		else if (state.phase === "review") renderReview(main, state.review_path, { call, toast, openDialog, refreshLibrary });
		else if (state.phase === "error") renderError();
	}
	const mm = document.getElementById("mic-meter");
	if (mm) mm.innerHTML = meter(state.levels?.mic || 0, 10, { peak: true });
	if (state.phase === "countdown") document.getElementById("bigtime").textContent = state.countdown;
}

function apply(next) {
	if (!setup) return;
	const refresh = state?.transcriber_ready !== next.transcriber_ready;
	const selectionChanged = state?.review_path !== next.review_path;
	state = next;
	if (refresh) renderChrome();
	if (selectionChanged) renderLibrary();
	updateLogo(next.phase);
	clock = { base: state.elapsed_ms || 0, at: performance.now(), running: state.phase === "recording" || state.phase === "drawing" };
	render();
}

setInterval(() => {
	const el = document.getElementById("bigtime");
	if (el && clock.running) el.textContent = fmtTime(clock.base + performance.now() - clock.at);
}, 250);

async function refreshSources({ silent = false } = {}) {
	if (!setup) return;
	const found = await call("list_sources");
	setup.sources = found;
	renderIdle();
	if (!silent) {
		const d = found.displays?.length || 0;
		const w = found.windows?.length || 0;
		toast({ text: "Sources refreshed", detail: `${d} display${d === 1 ? "" : "s"}, ${w} window${w === 1 ? "" : "s"}` });
	}
}

document.addEventListener("keydown", (e) => {
	if (e.key === "Escape" && sourcePickerOpen) {
		sourcePickerOpen = false;
		renderIdle();
	}
});

document.addEventListener("click", async (e) => {
	const t = e.target;
	if (sourcePickerOpen && !t.closest(".source-pop") && !t.closest(".source-bar") && !t.closest("[data-source-kind]")) {
		sourcePickerOpen = false;
		renderIdle();
	}
	const lib = t.closest(".rec-item");
	if (lib) return call("open_bundle", { path: lib.dataset.path });
	const mode = t.closest("[data-mode]");
	if (mode && setup) {
		const m = mode.dataset.mode;
		if (m === setup.settings.mode) return;
		setup.settings = { ...setup.settings, mode: m, system_audio: m === "meeting", live: m === "meeting" };
		renderIdle();
		return call("set_settings", { settings: setup.settings });
	}
	const srcKind = t.closest("[data-source-kind]");
	if (srcKind && setup) {
		const kind = srcKind.dataset.sourceKind;
		const displays = setup.sources?.displays || [];
		const windows = setup.sources?.windows || [];
		if (kind === "display") {
			const cur = setup.settings.source?.kind === "display" && setup.settings.source.id
				? displays.find((d) => d.id === setup.settings.source.id)
				: null;
			const target = cur || displays.find((d) => d.main) || displays[0];
			setup.settings = {
				...setup.settings,
				source: target ? { kind: "display", id: target.id, name: target.name } : { kind: "display" },
			};
			sourcePickerOpen = false;
			renderIdle();
			return call("set_settings", { settings: setup.settings });
		}
		if (kind === "window") {
			const cur = setup.settings.source?.kind === "window"
				? windows.find((w) => w.id === setup.settings.source.id)
				: null;
			const target = cur || windows[0] || null;
			setup.settings = {
				...setup.settings,
				source: target
					? { kind: "window", id: target.id, app: target.app, title: target.title }
					: { kind: "window", id: "" },
			};
			sourcePickerOpen = true;
			renderIdle();
			if (target) return call("set_settings", { settings: setup.settings });
			return;
		}
	}
	const pickDisp = t.closest("[data-pick-display]");
	if (pickDisp && setup) {
		const id = pickDisp.dataset.pickDisplay;
		const d = (setup.sources?.displays || []).find((x) => x.id === id);
		if (!d) return;
		setup.settings = { ...setup.settings, source: { kind: "display", id: d.id, name: d.name } };
		sourcePickerOpen = false;
		renderIdle();
		return call("set_settings", { settings: setup.settings });
	}
	const pickWin = t.closest("[data-pick-window]");
	if (pickWin && setup) {
		const id = pickWin.dataset.pickWindow;
		const w = (setup.sources?.windows || []).find((x) => x.id === id);
		if (!w) return;
		setup.settings = { ...setup.settings, source: { kind: "window", id: w.id, app: w.app, title: w.title } };
		sourcePickerOpen = false;
		renderIdle();
		return call("set_settings", { settings: setup.settings });
	}
	const pick = t.closest("[data-setting]");
	if (pick && setup) {
		const k = pick.dataset.setting;
		setup.settings = { ...setup.settings, [k]: pick.dataset.value ?? !setup.settings[k] };
		renderIdle();
		return call("set_settings", { settings: setup.settings });
	}
	const win = t.closest("[data-win]");
	if (win) {
		const w = window.__TAURI__?.window?.getCurrentWindow?.();
		if (!w) return;
		if (win.dataset.win === "minimize") w.minimize();
		else if (win.dataset.win === "maximize") w.toggleMaximize();
		else w.close();
		return;
	}
	const privacy = t.closest("[data-privacy]");
	if (privacy) return call("open_privacy", { pane: privacy.dataset.privacy });
	const act = t.closest("[data-act]")?.dataset.act;
	if (!act || t.closest("#modal")) return;
	if (act === "toggle-source-picker") {
		sourcePickerOpen = !sourcePickerOpen;
		renderIdle();
		if (sourcePickerOpen) refreshSources({ silent: true }).catch(() => {});
		return;
	}
	if (act === "refresh-sources") return refreshSources();
	if (act === "request-access" || act === "check-access") {
		if (act === "request-access") await call("request_permissions");
		setup = await invoke("get_setup");
		shown = null;
		return render();
	}
	if (act === "import") importDialog();
	else if (act === "start") { sourcePickerOpen = false; call("start_recording"); }
	else if (act === "stop") call("stop_recording");
	else if (act === "pause") call("toggle_pause");
	else if (act === "retry") call("retry");
	else if (act === "idle") {
		setup = await invoke("get_setup").catch(() => setup);
		call("go_idle");
	}
});

listen("state", apply);
listen("toast", toast);
listen("library", refreshLibrary);
setup = await invoke("get_setup");
await refreshLibrary();
apply(await invoke("get_state"));
