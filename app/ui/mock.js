const params = new URLSearchParams(location.search);
const BUNDLE = "/home/kaito/Recordings/agentrec/2026-12-16_2231_checkout-sync.agentrec";

const transcript = {
	schema: "agentrec.transcript/v1",
	language: "en",
	granularity: "word",
	speakers: [
		{ id: "you", label: "You", source: "mic" },
		{ id: "priya", label: "Priya", source: "import" },
		{ id: "sam", label: "Sam", source: "import" },
	],
	tracks: [
		{ id: "mic", origin: "on_device", audio: "audio/mic.wav", engine: "transcribe.cpp 0.6.0", model: "parakeet-tdt-0.6b-v3" },
		{ id: "system", origin: "on_device", audio: "audio/system.wav", engine: "transcribe.cpp 0.6.0", model: "parakeet-tdt-0.6b-v3" },
		{ id: "import", origin: "import", file: "imports/zoom-transcript.vtt", used_for: "speakers" },
	],
	segments: [
		{ start_ms: 600, end_ms: 3200, track: "mic", speaker: "you", text: "Priya, can you share checkout on staging? I want the agent to see it." },
		{ start_ms: 3400, end_ms: 5600, track: "system", speaker: "priya", text: "Okay, sharing staging now, narrowed to tablet width." },
		{ start_ms: 5800, end_ms: 9100, track: "system", speaker: "priya", text: "So on anything under 768 pixels the login button slides under the search field." },
		{ start_ms: 9300, end_ms: 11600, track: "mic", speaker: "you", text: "Right, I see it. Let me mark that for the agent." },
		{ start_ms: 11900, end_ms: 14800, track: "system", speaker: "sam", text: "And the coupon field loses focus every time the total refreshes." },
		{ start_ms: 15000, end_ms: 17200, track: "mic", speaker: "you", text: "Okay, that's two. I'll box the coupon one as well." },
		{ start_ms: 17500, end_ms: 20700, track: "system", speaker: "sam", text: "Can the agent also check the mobile breakpoints before we ship?" },
	],
	words: [],
};

const manifest = {
	schema: "agentrec.bundle/v1",
	id: "2026-12-16_2231_checkout-sync",
	title: "Checkout sync with Priya and Sam",
	created_at: "2026-12-16T22:31:04+11:00",
	duration_ms: 21150,
	mode: "meeting",
	recorder: { version: "0.1.0", os: "linux", capture: "x11-ffmpeg" },
	video: { file: "video.mp4", width: 1920, height: 1200, fps: 30, overlay: "burned", subtitles: "mov_text" },
	audio: { tracks: [
		{ id: "mic", file: "audio/mic.wav", device: "USB Audio", sample_rate: 16000, channels: 1 },
		{ id: "system", file: "audio/system.wav", device: "speakers.monitor", sample_rate: 16000, channels: 1 },
	] },
	transcript: { file: "transcript.json", language: "en", granularity: "word" },
	captions: "captions.vtt",
	imports: [{ file: "imports/zoom-transcript.vtt", format: "vtt-zoom", offset_ms: 1800, matched_words: 2875, confidence: "high" }],
	pauses: [],
	annotations: [
		{ id: "m1", kind: "mark", t: 10200, label: "login overlap", at: [1312, 120] },
		{ id: "a1", kind: "box", t_start: 10600, t_end: 11400, t_cleared: 16000, color: "#FF514D", bbox: [1248, 96, 212, 48] },
		{ id: "a2", kind: "arrow", t_start: 15600, t_end: 16300, t_cleared: null, color: "#FFC53D", bbox: [880, 610, 240, 140], from: [880, 750], to: [1120, 610] },
	],
	frames: [
		{ id: "f01", t: 600, reason: "start", annotations: [], file: "frames/f01.png", words: null },
		{ id: "f02", t: 11400, reason: "mark", annotations: ["m1", "a1"], file: "frames/f02.png", words: null },
		{ id: "f03", t: 16300, reason: "annotation", annotations: ["a2"], file: "frames/f03.png", words: null },
	],
	contact_sheet: "frames/contact-sheet.png",
	readme: "README.md",
};

const library = [
	{ path: BUNDLE, title: manifest.title, mode: "meeting", duration_ms: 1421000, created_at: "2026-12-16T22:31:04+11:00", thumb: null },
	{ path: "/home/kaito/Recordings/agentrec/2026-12-16_1804_login.agentrec", title: "Login button overlaps on narrow widths", mode: "walkthrough", duration_ms: 94000, created_at: "2026-12-16T18:04:00+11:00", thumb: `${BUNDLE}/frames/f02.png` },
	{ path: "/home/kaito/Recordings/agentrec/2026-12-16_1122_onboarding.agentrec", title: "Onboarding copy pass", mode: "walkthrough", duration_ms: 252000, created_at: "2026-12-16T11:22:00+11:00", thumb: null },
	{ path: "/home/kaito/Recordings/agentrec/2026-12-15_0930_standup.agentrec", title: "Zoom standup, 15 Dec", mode: "import", duration_ms: 1868000, created_at: "2026-12-15T09:30:00+11:00", thumb: null },
	{ path: "/home/kaito/Recordings/agentrec/2026-12-14_1540_upload.agentrec", title: "Flaky upload progress bar", mode: "walkthrough", duration_ms: 52000, created_at: "2026-12-14T15:40:00+11:00", thumb: `${BUNDLE}/frames/f01.png` },
];

const settings = { mode: params.get("mode") === "meeting" ? "meeting" : "walkthrough", system_audio: params.get("mode") === "meeting", live: params.get("mode") === "meeting", overlay_layout: params.get("layout") === "caption" ? "caption" : "side", resolution: params.get("resolution") || "1080p" };

const mac = /Macintosh/.test(navigator.userAgent);
const SYMBOLS = { Ctrl: "⌃", Alt: "⌥", Shift: "⇧", Super: "⌘" };
const LABELS = { toggle: "start/stop", draw: "draw", pause: "pause", mark: "mark", overlay: "transcript", panel: "panel" };
const KEYS = { toggle: "Space", draw: "D", pause: "P", mark: "M", overlay: "T", panel: "A" };
/** `?taken=panel` starts with that action's shortcut in use by another app. */
function shortcutEntry(action, text, error = null) {
	const show = (names) => names.map((k) => (mac && SYMBOLS[k]) || k);
	const join = (keys) => keys.join(mac ? "" : "+");
	const typed = Object.entries(SYMBOLS).reduce((t, [name, symbol]) => t.replace(symbol, `${name}+`), text).split("+");
	return { action, label: LABELS[action], keys: show(typed), text: join(show(typed)), default: join(show(["Ctrl", "Alt", "Shift", KEYS[action]])), error };
}

const setup = {
	display: {
		name: "Built-in Retina Display", width: 1920, height: 1200, fps: 30,
		source: { width: 2880, height: 1800 },
		resolutions: [{ id: "native", width: 2880, height: 1800 }, { id: "1080p", width: 1920, height: 1200 }, { id: "720p", width: 1280, height: 800 }],
	},
	mic: { device: "USB Audio · Shure MV7" },
	system: { device: "Built-in Audio Analog Stereo (monitor)" },
	transcriber: { engine: "transcribe.cpp 0.6.0", model: "parakeet-tdt-0.6b-v3", backend: "cpu" },
	library_dir: "/home/kaito/Recordings/agentrec",
	free_gb: 38,
	settings,
	shortcuts: Object.keys(KEYS).map((a) => shortcutEntry(a, `Ctrl+Alt+Shift+${KEYS[a]}`, params.get("taken") === a ? "This is not available. The system or another app may be using it." : null)),
};

const phase = params.get("phase") || "idle";
const state = {
	phase,
	mode: settings.mode,
	countdown: 3,
	elapsed_ms: phase === "paused" ? 42000 : settings.mode === "meeting" ? 727000 : 42000,
	levels: { mic: 0.6, system: 0.75 },
	no_call_audio: params.has("nocall"),
	system_audio: settings.system_audio,
	overlay_visible: settings.live,
	transcriber_ready: true,
	processing: phase === "processing" ? {
		title: "Login button overlaps on narrow widths",
		duration_ms: 94000,
		steps: [
			{ name: "Video saved", status: "done", detail: "video.mp4 · 48 MB" },
			{ name: "Transcribing on-device", status: "running", detail: "" },
			{ name: "Key frames", status: "pending", detail: "up to 20" },
			{ name: "Bundle and README", status: "pending", detail: "" },
		],
		progress: 0.62,
		eta_s: 40,
	} : null,
	review_path: phase === "review" ? BUNDLE : null,
	error: phase === "error" ? { step: "screen capture", message: "ffmpeg x11grab exited with status 1: Cannot open display :0." } : null,
};

const listeners = {};
export function listen(event, cb) {
	(listeners[event] ||= []).push(cb);
	return Promise.resolve(() => {});
}
function emit(event, payload) {
	for (const cb of listeners[event] || []) cb(structuredClone(payload));
}
function setPhase(next, patch = {}) {
	Object.assign(state, { phase: next }, patch);
	emit("state", state);
}

const captionsVtt = "WEBVTT\n\n" + transcript.segments.map((s, i) => {
	const ts = (ms) => new Date(ms).toISOString().slice(11, 23);
	const who = transcript.speakers.find((p) => p.id === s.speaker).label;
	return `${i + 1}\n${ts(s.start_ms)} --> ${ts(s.end_ms)}\n<v ${who}>${s.text}\n`;
}).join("\n");
const captionsUrl = URL.createObjectURL(new Blob([captionsVtt], { type: "text/vtt" }));

export function fileUrl(path) {
	if (path.endsWith("video.mp4")) return new URL("../../fixtures/video/demo.mp4", import.meta.url).href;
	if (path.endsWith(".vtt")) return captionsUrl;
	if (path.endsWith(".png")) return new URL("assets/clouds-desktop.png", import.meta.url).href;
	return path;
}

function prompt(path, task) {
	return `Read ${path}/README.md first. It turns a screen recording into text and images:\nwhat was said and by whom, what was drawn and marked, and key frames.\nTimes are ms into video.mp4. Coordinates are pixels in the frame images.\n\n${task}`;
}

const handlers = {
	get_state: () => state,
	get_setup: () => setup,
	set_settings: ({ settings: s }) => { Object.assign(settings, s); state.mode = settings.mode; emit("state", state); },
	get_shortcuts: () => setup.shortcuts,
	// shortcuts.rs has the real rules. This refuses only a repeat, to show how the dialog reports one.
	set_shortcuts: ({ shortcuts }) => {
		const list = Object.keys(KEYS).map((a) => shortcutEntry(a, shortcuts[a]));
		const twice = list.find((s, i) => list.findIndex((o) => o.text === s.text) < i);
		if (twice) throw { action: twice.action, message: `${twice.text} is already used for ${list.find((s) => s.text === twice.text).label}.` };
		setup.shortcuts = list;
		emit("shortcuts", list);
	},
	hold_shortcuts: ({ held }) => { (globalThis.holds ??= []).push(held); },
	list_library: () => library,
	open_bundle: ({ path }) => setPhase("review", { review_path: path }),
	load_bundle: ({ path }) => ({ path, manifest, transcript }),
	start_recording: () => setPhase("countdown", { countdown: 3, elapsed_ms: 0 }),
	stop_recording: () => setPhase("processing"),
	toggle_pause: () => setPhase(state.phase === "paused" ? "recording" : "paused"),
	toggle_draw: () => setPhase(state.phase === "drawing" ? "recording" : "drawing"),
	toggle_overlay: () => { state.overlay_visible = !state.overlay_visible; emit("state", state); },
	cancel_countdown: () => setPhase("idle"),
	mark: ({ at }) => { console.log("mark", at); emit("toast", { text: "Marked", detail: "key frame queued" }); },
	go_idle: () => setPhase("idle", { review_path: null, error: null }),
	retry: () => setPhase("processing"),
	draw_commit: ({ ann }) => console.log("draw_commit", ann),
	draw_undo: () => console.log("draw_undo"),
	draw_clear: () => console.log("draw_clear"),
	copy_for_agent: ({ path, target, task }) => {
		const p = prompt(path, task);
		return target === "cursor" ? p : `${target} "${p}"`;
	},
	copy_text: () => {},
	reveal: () => {},
	export_captions: ({ path }) => `${path}/captions.vtt`,
	set_title: ({ title }) => { manifest.title = title; },
	set_mark_label: ({ id, label }) => { const m = manifest.annotations.find((a) => a.id === id); if (m) m.label = label; },
	attach_transcript: ({ file }) => ({ offset_ms: 1800, matched_words: 2875, confidence: "high", file }),
	import_media: () => BUNDLE,
};

export async function invoke(cmd, args) {
	const h = handlers[cmd];
	if (!h) throw new Error(`mock: unknown command ${cmd}`);
	return structuredClone(h(args) ?? null);
}

if (params.has("live")) {
	setTimeout(() => emit("live", liveSample), 0);
}
export const liveSample = {
	lines: [
		{ t_ms: 1361000, speaker: "you", text: "Priya, can you share checkout on staging? I want the agent to see it.", draft: "" },
		{ t_ms: 1368000, speaker: "call", text: "Okay, sharing staging now, narrowed to tablet width.", draft: "" },
		{ t_ms: 1382000, speaker: "call", text: "So on anything under 768 pixels the login button slides under the search field.", draft: "" },
		{ t_ms: 1389000, speaker: "you", text: "Right, I see it. Let me mark that for the agent.", draft: "" },
		{ t_ms: 1395000, speaker: "call", text: "And the coupon field loses focus every time the total refreshes.", draft: "" },
		{ t_ms: 1401000, speaker: "you", text: "Okay, that's two. I'll box the coupon one as well.", draft: "" },
		{ t_ms: 1406000, speaker: "call", text: "Can the agent also check the mobile breakpoints", draft: "before we" },
	],
	marks: [{ t_ms: 1392000, label: "login overlap" }],
};
