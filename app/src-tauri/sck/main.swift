// agentrec-sck: the macOS capture source for agentrec.
//
//   agentrec-sck info      JSON with permissions, microphone and displays
//   agentrec-sck request   ask for Screen Recording and Microphone access, then print info
//   agentrec-sck capture --display ID --width W --height H --fps N --start-us T0
//                        --video FIFO [--mic FIFO] [--system FIFO] [--exclude-pid PID]
//
// capture writes raw NV12 frames at a constant rate starting at wall time T0, and
// 48 kHz mono s16le audio placed by sample position from T0. ffmpeg reads each FIFO
// with -itsoffset T0, so every track lands on the same wall clock as the rest of
// agentrec. Closing stdin stops the capture; the tracks are padded to that moment.

import AVFoundation
import AppKit
import CoreGraphics
import CoreMedia
import Foundation
import ScreenCaptureKit

setvbuf(stdout, nil, _IOLBF, 0)
signal(SIGPIPE, SIG_IGN)

func log(_ msg: String) {
    FileHandle.standardError.write(("agentrec-sck: " + msg + "\n").data(using: .utf8)!)
}

func fail(_ msg: String, code: Int32 = 1) -> Never {
    log(msg)
    exit(code)
}

func printJSON(_ obj: Any) {
    let data = try! JSONSerialization.data(withJSONObject: obj, options: [.sortedKeys])
    FileHandle.standardOutput.write(data)
    FileHandle.standardOutput.write("\n".data(using: .utf8)!)
}

func wallNow() -> Double { Date().timeIntervalSince1970 }

func micStatus() -> String {
    switch AVCaptureDevice.authorizationStatus(for: .audio) {
    case .authorized: return "granted"
    case .denied: return "denied"
    case .restricted: return "restricted"
    case .notDetermined: return "not_determined"
    @unknown default: return "unknown"
    }
}

func displays() -> [[String: Any]] {
    var count: UInt32 = 0
    CGGetActiveDisplayList(0, nil, &count)
    var ids = [CGDirectDisplayID](repeating: 0, count: Int(count))
    CGGetActiveDisplayList(count, &ids, &count)
    var names: [CGDirectDisplayID: String] = [:]
    for screen in NSScreen.screens {
        if let n = screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber {
            names[CGDirectDisplayID(n.uint32Value)] = screen.localizedName
        }
    }
    return ids.map { id in
        let b = CGDisplayBounds(id)
        let mode = CGDisplayCopyDisplayMode(id)
        return [
            "id": Int(id), "main": CGDisplayIsMain(id) != 0, "name": names[id] ?? "Display \(id)",
            "x": Int(b.origin.x), "y": Int(b.origin.y), "width": Int(b.width), "height": Int(b.height),
            "pixel_width": mode?.pixelWidth ?? Int(b.width), "pixel_height": mode?.pixelHeight ?? Int(b.height),
        ]
    }
}

func info() -> [String: Any] {
    [
        "screen": CGPreflightScreenCaptureAccess(),
        "mic": micStatus(),
        "mic_name": AVCaptureDevice.default(for: .audio)?.localizedName ?? "",
        "displays": displays(),
    ]
}

func requestMic() -> Bool {
    if AVCaptureDevice.authorizationStatus(for: .audio) == .authorized { return true }
    let sem = DispatchSemaphore(value: 0)
    var ok = false
    AVCaptureDevice.requestAccess(for: .audio) { granted in
        ok = granted
        sem.signal()
    }
    sem.wait()
    return ok
}

/// Write all of `n` bytes, or return false once the reader has gone.
func writeAll(_ fd: Int32, _ ptr: UnsafeRawPointer, _ n: Int) -> Bool {
    var done = 0
    while done < n {
        let r = Darwin.write(fd, ptr + done, n - done)
        if r < 0 {
            if errno == EINTR { continue }
            return false
        }
        done += r
    }
    return true
}

func openFifo(_ path: String) -> Int32 {
    let fd = Darwin.open(path, O_WRONLY)
    if fd < 0 { fail("open \(path): \(String(cString: strerror(errno)))") }
    return fd
}

/// Host clock (mach time, which ScreenCaptureKit and AVCaptureSession stamp buffers
/// with) to wall-clock seconds. Measured once, so durations stay on the host clock.
let hostToWall: Double = wallNow() - CMClockGetTime(CMClockGetHostTimeClock()).seconds

func bufferWall(_ sb: CMSampleBuffer, frames: Int, rate: Double) -> Double {
    let pts = CMSampleBufferGetPresentationTimeStamp(sb)
    let now = wallNow()
    let arrivalStart = now - Double(frames) / rate
    guard pts.isValid else { return arrivalStart }
    let w = pts.seconds + hostToWall
    return abs(w - now) < 2 ? w : arrivalStart
}

/// Any linear PCM buffer to mono Int16 at its own rate.
func monoInt16(_ sb: CMSampleBuffer) -> (samples: [Int16], rate: Double)? {
    guard let fmt = CMSampleBufferGetFormatDescription(sb),
          let asbd = CMAudioFormatDescriptionGetStreamBasicDescription(fmt)?.pointee,
          asbd.mFormatID == kAudioFormatLinearPCM else { return nil }
    let frames = CMSampleBufferGetNumSamples(sb)
    if frames == 0 { return ([], asbd.mSampleRate) }
    let channels = Int(asbd.mChannelsPerFrame)
    let isFloat = asbd.mFormatFlags & kAudioFormatFlagIsFloat != 0
    let nonInterleaved = asbd.mFormatFlags & kAudioFormatFlagIsNonInterleaved != 0
    let bits = Int(asbd.mBitsPerChannel)
    guard (isFloat && bits == 32) || (!isFloat && bits == 16) else { return nil }

    let abl = AudioBufferList.allocate(maximumBuffers: max(channels, 1))
    defer { free(abl.unsafeMutablePointer) }
    var block: CMBlockBuffer?
    let st = CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(
        sb, bufferListSizeNeededOut: nil, bufferListOut: abl.unsafeMutablePointer,
        bufferListSize: AudioBufferList.sizeInBytes(maximumBuffers: max(channels, 1)),
        blockBufferAllocator: nil, blockBufferMemoryAllocator: nil,
        flags: kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment, blockBufferOut: &block)
    guard st == noErr else { return nil }

    func sample(_ buf: AudioBuffer, _ i: Int) -> Float {
        if isFloat { return buf.mData!.assumingMemoryBound(to: Float.self)[i] }
        return Float(buf.mData!.assumingMemoryBound(to: Int16.self)[i]) / 32768
    }
    var out = [Int16](repeating: 0, count: frames)
    for f in 0..<frames {
        var sum: Float = 0
        for c in 0..<channels {
            sum += nonInterleaved ? sample(abl[c], f) : sample(abl[0], f * channels + c)
        }
        let v = max(-1, min(1, sum / Float(max(channels, 1))))
        out[f] = Int16(v * 32767)
    }
    return (out, asbd.mSampleRate)
}

/// One audio FIFO. Samples land at their position from T0; gaps become silence and
/// overlaps are dropped, so the track length always equals elapsed wall time.
final class AudioSink {
    static let rate = 48000.0
    let queue: DispatchQueue
    let t0: Double
    var fd: Int32 = -1
    var written: Int64 = 0
    var timer: DispatchSourceTimer?

    init(path: String, label: String, t0: Double) {
        self.t0 = t0
        queue = DispatchQueue(label: "agentrec.\(label)")
        queue.async { self.fd = openFifo(path) }
        let t = DispatchSource.makeTimerSource(queue: queue)
        t.schedule(deadline: .now() + 0.1, repeating: 0.1)
        t.setEventHandler { [unowned self] in self.padTo(wallNow() - 0.3) }
        t.resume()
        timer = t
    }

    private func put(_ samples: ArraySlice<Int16>) {
        guard !samples.isEmpty else { return }
        let ok = samples.withUnsafeBytes { writeAll(fd, $0.baseAddress!, $0.count) }
        if !ok { fail("ffmpeg stopped reading audio", code: 3) }
        written += Int64(samples.count)
    }

    private func position(_ wall: Double) -> Int64 { Int64(((wall - t0) * AudioSink.rate).rounded()) }

    private func padTo(_ wall: Double) { padSamples(to: position(wall)) }

    private func padSamples(to due: Int64) {
        while written < due {
            put(ArraySlice(repeating: 0, count: Int(min(due - written, 4800))))
        }
    }

    func push(_ sb: CMSampleBuffer) {
        guard let (samples, rate) = monoInt16(sb) else { return }
        let resampled: [Int16]
        if rate == AudioSink.rate {
            resampled = samples
        } else {
            let n = Int(Double(samples.count) * AudioSink.rate / rate)
            resampled = (0..<n).map { samples[min(samples.count - 1, Int(Double($0) * rate / AudioSink.rate))] }
        }
        let start = bufferWall(sb, frames: samples.count, rate: rate)
        queue.async {
            let slack: Int64 = 2400
            var pos = self.position(start)
            var s = resampled[...]
            if pos < 0 {
                s = s.dropFirst(Int(-pos))
                pos = 0
            }
            if pos > self.written + slack {
                self.padSamples(to: pos)
            } else if pos < self.written - slack {
                s = s.dropFirst(Int(self.written - pos))
            }
            self.put(s)
        }
    }

    func finish(at stop: Double) {
        queue.sync {
            timer?.cancel()
            padTo(stop)
            close(fd)
        }
    }
}

/// The video FIFO: frame k is the newest captured image at T0 + k/fps.
final class VideoSink {
    let width: Int, height: Int, fps: Double, t0: Double
    let cond = NSCondition()
    var latest: Data?
    var stopAt: Double?
    let done = DispatchSemaphore(value: 0)

    init(path: String, width: Int, height: Int, fps: Int, t0: Double) {
        self.width = width
        self.height = height
        self.fps = Double(fps)
        self.t0 = t0
        Thread.detachNewThread { self.run(path) }
    }

    func offer(_ pb: CVPixelBuffer) {
        CVPixelBufferLockBaseAddress(pb, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(pb, .readOnly) }
        guard CVPixelBufferGetPlaneCount(pb) == 2,
              CVPixelBufferGetWidthOfPlane(pb, 0) == width,
              CVPixelBufferGetHeightOfPlane(pb, 0) == height else {
            log("skipped a frame of unexpected size \(CVPixelBufferGetWidth(pb))x\(CVPixelBufferGetHeight(pb))")
            return
        }
        var data = Data(count: width * height * 3 / 2)
        data.withUnsafeMutableBytes { dst in
            var o = 0
            for (plane, rows) in [(0, height), (1, height / 2)] {
                let base = CVPixelBufferGetBaseAddressOfPlane(pb, plane)!
                let stride = CVPixelBufferGetBytesPerRowOfPlane(pb, plane)
                for r in 0..<rows {
                    memcpy(dst.baseAddress! + o, base + r * stride, width)
                    o += width
                }
            }
        }
        cond.lock()
        latest = data
        cond.signal()
        cond.unlock()
    }

    func stop(at wall: Double) {
        cond.lock()
        stopAt = wall
        cond.signal()
        cond.unlock()
        done.wait()
    }

    private func run(_ path: String) {
        let fd = openFifo(path)
        var k: Int64 = 0
        while true {
            cond.lock()
            while latest == nil && stopAt == nil { cond.wait() }
            let frame = latest
            let end = stopAt
            cond.unlock()
            let now = wallNow()
            let horizon = end ?? now
            let due = Int64(((horizon - t0) * fps).rounded(.down))
            if let frame, k <= due {
                let ok = frame.withUnsafeBytes { writeAll(fd, $0.baseAddress!, $0.count) }
                if !ok { fail("ffmpeg stopped reading video", code: 3) }
                k += 1
                continue
            }
            if end != nil { break }
            let next = t0 + Double(k) / fps
            cond.lock()
            if stopAt == nil { _ = cond.wait(until: Date(timeIntervalSince1970: next)) }
            cond.unlock()
        }
        close(fd)
        done.signal()
    }
}

final class Capture: NSObject, SCStreamOutput, SCStreamDelegate, AVCaptureAudioDataOutputSampleBufferDelegate {
    var video: VideoSink?
    var system: AudioSink?
    var mic: AudioSink?

    func stream(_ stream: SCStream, didOutputSampleBuffer sb: CMSampleBuffer, of type: SCStreamOutputType) {
        guard sb.isValid else { return }
        switch type {
        case .screen:
            guard let attachments = CMSampleBufferGetSampleAttachmentsArray(sb, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]],
                  let raw = attachments.first?[.status] as? Int,
                  SCFrameStatus(rawValue: raw) == .complete,
                  let pb = CMSampleBufferGetImageBuffer(sb) else { return }
            video?.offer(pb)
        case .audio:
            system?.push(sb)
        default:
            break
        }
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        fail("ScreenCaptureKit stopped: \(error.localizedDescription)", code: 2)
    }

    func captureOutput(_ output: AVCaptureOutput, didOutput sb: CMSampleBuffer, from connection: AVCaptureConnection) {
        mic?.push(sb)
    }
}

func arg(_ name: String, _ args: [String]) -> String? {
    guard let i = args.firstIndex(of: "--" + name), i + 1 < args.count else { return nil }
    return args[i + 1]
}

func capture(_ args: [String]) {
    func need(_ n: String) -> String {
        guard let v = arg(n, args) else { fail("missing --\(n)") }
        return v
    }
    guard let displayID = UInt32(need("display")), let width = Int(need("width")), let height = Int(need("height")),
          let fps = Int(need("fps")), let startUs = Double(need("start-us")) else { fail("bad numeric argument") }
    let t0 = startUs / 1e6
    let excludePid = arg("exclude-pid", args).flatMap { Int32($0) }
    if !CGPreflightScreenCaptureAccess() {
        fail("Screen Recording permission is off for agentrec. Turn it on in System Settings > Privacy & Security > Screen Recording, then restart agentrec.")
    }

    let cap = Capture()
    var session: AVCaptureSession?
    if let micPath = arg("mic", args) {
        if !requestMic() {
            fail("Microphone permission is off for agentrec. Turn it on in System Settings > Privacy & Security > Microphone.")
        }
        guard let dev = AVCaptureDevice.default(for: .audio) else { fail("no microphone found") }
        let s = AVCaptureSession()
        do {
            s.addInput(try AVCaptureDeviceInput(device: dev))
        } catch {
            fail("open microphone \(dev.localizedName): \(error.localizedDescription)")
        }
        let out = AVCaptureAudioDataOutput()
        out.audioSettings = [
            AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: 48000, AVNumberOfChannelsKey: 1,
            AVLinearPCMBitDepthKey: 16, AVLinearPCMIsFloatKey: false, AVLinearPCMIsBigEndianKey: false,
            AVLinearPCMIsNonInterleaved: false,
        ]
        out.setSampleBufferDelegate(cap, queue: DispatchQueue(label: "agentrec.mic.in"))
        s.addOutput(out)
        cap.mic = AudioSink(path: micPath, label: "mic", t0: t0)
        session = s
    }
    cap.video = VideoSink(path: need("video"), width: width, height: height, fps: fps, t0: t0)
    let systemPath = arg("system", args)
    if let p = systemPath { cap.system = AudioSink(path: p, label: "system", t0: t0) }

    var stream: SCStream?
    let started = DispatchSemaphore(value: 0)
    Task.detached {
        do {
            let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
            guard let display = content.displays.first(where: { $0.displayID == displayID }) else {
                fail("display \(displayID) is not available")
            }
            let ours = content.applications.filter { $0.processID == excludePid }
            let filter = SCContentFilter(display: display, excludingApplications: ours, exceptingWindows: [])
            let cfg = SCStreamConfiguration()
            cfg.width = width
            cfg.height = height
            cfg.minimumFrameInterval = CMTime(value: 1, timescale: CMTimeScale(fps))
            cfg.pixelFormat = kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
            cfg.showsCursor = true
            cfg.queueDepth = 6
            if systemPath != nil {
                cfg.capturesAudio = true
                cfg.sampleRate = 48000
                cfg.channelCount = 1
                cfg.excludesCurrentProcessAudio = true
            }
            let s = SCStream(filter: filter, configuration: cfg, delegate: cap)
            try s.addStreamOutput(cap, type: .screen, sampleHandlerQueue: DispatchQueue(label: "agentrec.screen"))
            if systemPath != nil {
                try s.addStreamOutput(cap, type: .audio, sampleHandlerQueue: DispatchQueue(label: "agentrec.system.in"))
            }
            try await s.startCapture()
            stream = s
            log("capturing display \(displayID) at \(width)x\(height), excluding \(ours.count) app(s)")
        } catch {
            fail("start ScreenCaptureKit: \(error.localizedDescription)", code: 2)
        }
        started.signal()
    }
    started.wait()
    session?.startRunning()
    print("ready")

    _ = FileHandle.standardInput.readDataToEndOfFile()
    let stop = wallNow()
    session?.stopRunning()
    stream?.stopCapture { _ in }
    cap.video?.stop(at: stop)
    cap.mic?.finish(at: stop)
    cap.system?.finish(at: stop)
    exit(0)
}

let argv = Array(CommandLine.arguments.dropFirst())
switch argv.first {
case "info":
    printJSON(info())
case "request":
    _ = CGRequestScreenCaptureAccess()
    _ = requestMic()
    printJSON(info())
case "capture":
    capture(Array(argv.dropFirst()))
default:
    fail("usage: agentrec-sck info | request | capture --display ID --width W --height H --fps N --start-us T0 --video FIFO [--mic FIFO] [--system FIFO] [--exclude-pid PID]")
}
