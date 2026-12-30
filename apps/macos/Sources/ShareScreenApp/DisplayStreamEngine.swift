import AppKit
import CoreMedia
import ScreenCaptureKit
import ShareScreenFFI
import VideoToolbox
import VirtualDisplayBridge

/// One native virtual display, one capture/encoder lifetime. Never captures the Mac main screen.
final class DisplayStreamEngine: NSObject, SCStreamOutput, SCStreamDelegate {
    var profile = StreamProfile() {
        didSet {
            rateControl = RateControl()
            targetRate = profile.bitrate
        }
    }
    private var rateControl = RateControl()
    private(set) var targetRate = StreamProfile().bitrate
    func adapt(
        rtt: Double?, writtenFPS: Double?, writeMS: Double? = nil, queueMS: Double? = nil,
        performance: EncodedFrameGate.Snapshot
    ) {
        guard profile.adaptive else { return }
        let next = rateControl.target(
            base: profile.bitrate, current: targetRate, rtt: rtt, sent: performance.sentFPS,
            dropped: performance.droppedFPS, writtenFPS: writtenFPS, writeMS: writeMS,
            frameMS: 1000 / Double(profile.fps), queueMS: queueMS)
        guard next != targetRate else { return }
        if let encoder,
            VTSessionSetProperty(encoder, key: kVTCompressionPropertyKey_AverageBitRate, value: NSNumber(value: next))
                == noErr
        {
            targetRate = next
            // The peak follows the average; an encoder without the property keeps the old one.
            _ = VTSessionSetProperty(
                encoder, key: kVTCompressionPropertyKey_DataRateLimits, value: Self.dataRateLimits(bitrate: next))
        }
    }
    private var displayHandle: UnsafeMutableRawPointer?
    private(set) var displayID: CGDirectDisplayID = 0
    /// Native origin that matches the logical arrangement; set before `start()`.
    /// Nil means the receiver touches no Mac display in the arrangement.
    var alignedOrigin: CGPoint?
    /// False when the receiver draws the cursor itself; set before `start()`.
    var capturesCursor = true
    /// How the last placement ended: "aligned", "detached" or "system".
    private(set) var placement = "system"
    private var originalDisplays: Set<CGDirectDisplayID> = []
    private var originalMain: CGDirectDisplayID = 0
    private var capture: SCStream?
    private var encoder: VTCompressionSession?
    private let queue = DispatchQueue(label: "dev.sharescreen.encode", qos: .userInitiated)
    private var activity: NSObjectProtocol?
    private let lock = NSLock()
    private let frameGate = EncodedFrameGate()
    var performance: EncodedFrameGate.Snapshot { frameGate.snapshot() }
    /// Key frames the receiver asked for in this stream.
    var refreshRequests: Int { frameGate.refreshRequests }
    private var running = false
    private var nextFrame: UInt64 = 0
    var writable: (() -> Bool)?
    /// The receiver lost its reference frames and asked for a key frame.
    var refreshRequested: (() -> Bool)?
    /// The receiver asks for a key frame when it needs one (Windows); set before `start()`.
    var receiverAsksForKeyFrames = false
    private var keyFrameInterval: Int { profile.keyFrameInterval(receiverAsks: receiverAsksForKeyFrames) }
    private var submitted: UInt64 = 0
    // Accessed on the serial capture queue. Retain at most one surface.
    private var tail: (buffer: CVPixelBuffer, time: CMTime)?
    /// 4:4:4 (0.15): the capture is BGRA and this turns it into 4:4:4 YCbCr for the encoder,
    /// which encodes HEVC RExt 4:4:4 from such input. Encoders given BGRA pick 4:2:0.
    private var sharpTransfer: VTPixelTransferSession?
    private var sharpPool: CVPixelBufferPool?
    private var captureRevision: UInt64 = 0
    private var lastPTS = CMTime.invalid
    private var epoch: UInt = 1
    private var frameCallback: ((Data, UInt64) -> Bool)?
    private var errorCallback: ((String) -> Void)?
    var onFrame: ((Data, UInt64) -> Bool)? {
        get {
            lock.lock()
            defer { lock.unlock() }
            return frameCallback
        }
        set {
            lock.lock()
            frameCallback = newValue
            lock.unlock()
        }
    }
    var onError: ((String) -> Void)? {
        get {
            lock.lock()
            defer { lock.unlock() }
            return errorCallback
        }
        set {
            lock.lock()
            errorCallback = newValue
            lock.unlock()
        }
    }
    var bounds: CGRect { CGDisplayBounds(displayID) }

    func create() throws {
        guard displayHandle == nil else { throw StreamError.message("虛擬螢幕已存在") }
        var displays = [CGDirectDisplayID](repeating: 0, count: 32)
        var count: UInt32 = 0
        guard CGGetOnlineDisplayList(32, &displays, &count) == .success, count > 0 else {
            throw StreamError.message("無法取得 Mac 螢幕配置")
        }
        originalDisplays = Set(displays.prefix(Int(count)))
        originalMain = CGMainDisplayID()
        guard originalDisplays.contains(originalMain) else { throw StreamError.message("無法確認 Mac 主要螢幕") }
        guard CGPreflightScreenCaptureAccess() else {
            throw StreamError.message("請先在系統設定授予 ShareScreen 螢幕錄製權限，再重新開啟程式")
        }
        var id: UInt32 = 0
        var error = [CChar](repeating: 0, count: 256)
        guard
            let handle = ss_virtual_create(
                UInt32(profile.width), UInt32(profile.pixelHeight), UInt32(profile.fps),
                profile.usesHiDPI ? 1 : 0, &id, &error, error.count)
        else {
            throw StreamError.message("無法建立虛擬螢幕：" + String(cString: error))
        }
        displayHandle = handle
        displayID = id
        guard VirtualDisplayRegistration.isNew(id, original: originalDisplays) else {
            throw StreamError.message("新虛擬螢幕識別碼與原有螢幕重複，已拒絕擷取（ID \(id)）")
        }
    }
    private func placeVirtualDisplay() throws {
        let id = displayID
        var config: CGDisplayConfigRef?
        guard CGMainDisplayID() == originalMain else { throw StreamError.message("Mac 主要螢幕已變更，已取消延伸") }
        let main = CGDisplayBounds(originalMain)
        var displays = [CGDirectDisplayID](repeating: 0, count: 32)
        var count: UInt32 = 0
        guard CGGetActiveDisplayList(32, &displays, &count) == .success else {
            throw StreamError.message("無法讀取 Mac 螢幕位置")
        }
        let others = displays.prefix(Int(count)).filter { $0 != id }.map { CGDisplayBounds($0) }
        // Prefer the position the saved arrangement implies, so the native edge
        // is the logical edge. Otherwise meet the other displays at a corner only.
        let detached = VirtualDisplayPlacement.detachedOrigin(existing: others)
        guard let target = alignedOrigin ?? detached,
            abs(target.x) < Double(Int32.max / 2), abs(target.y) < Double(Int32.max / 2)
        else { throw StreamError.message("Mac 螢幕座標超出範圍") }
        guard CGBeginDisplayConfiguration(&config) == .success, let config else {
            throw StreamError.message("無法設定新虛擬螢幕位置")
        }
        guard CGConfigureDisplayMirrorOfDisplay(config, id, kCGNullDirectDisplay) == .success,
            CGConfigureDisplayOrigin(config, id, Int32(target.x), Int32(target.y)) == .success
        else {
            CGCancelDisplayConfiguration(config)
            throw StreamError.message("無法安置新虛擬螢幕，已取消切換")
        }
        guard CGCompleteDisplayConfiguration(config, .forSession) == .success else {
            throw StreamError.message("虛擬螢幕位置未能套用")
        }
        guard CGDisplayIsInMirrorSet(id) == 0 else { throw StreamError.message("無法啟用獨立延伸桌面，已取消鏡像擷取") }
        // macOS may move the display again. Routing reads the real bounds either
        // way; this only records whether the request was honoured.
        let actual = CGDisplayBounds(id).origin
        let honoured = abs(actual.x - target.x) <= 1 && abs(actual.y - target.y) <= 1
        placement = !honoured ? "system" : (alignedOrigin != nil ? "aligned" : "detached")
        CGWarpMouseCursorPosition(CGPoint(x: main.midX, y: main.midY))
    }
    @MainActor func start() async throws {
        guard displayID != 0 else { throw StreamError.message("虛擬螢幕尚未建立") }
        let generation = currentEpoch()
        let identifier = displayID
        var last = VirtualDisplayRegistration.Status(present: false, active: false, builtIn: true, main: 0)
        let ready = try await VirtualDisplayRegistration.wait(
            for: identifier, original: originalDisplays,
            current: { generation == self.currentEpoch() && identifier == self.displayID },
            observe: {
                var ids = [CGDirectDisplayID](repeating: 0, count: 32)
                var count: UInt32 = 0
                let present =
                    CGGetActiveDisplayList(32, &ids, &count) == .success && ids.prefix(Int(count)).contains(identifier)
                last = VirtualDisplayRegistration.Status(
                    present: present, active: CGDisplayIsActive(identifier) != 0,
                    builtIn: CGDisplayIsBuiltin(identifier) != 0, main: CGMainDisplayID())
                return last
            }, delay: { try await Task.sleep(nanoseconds: 50_000_000) })
        guard ready else {
            throw StreamError.message(
                "系統未完成獨立延伸螢幕註冊（ID \(identifier)、主要 \(last.main)、已列出 \(last.present)、活動 \(last.active)、內建 \(last.builtIn)）"
            )
        }
        try placeVirtualDisplay()
        // CoreGraphics and ScreenCaptureKit publish the new display independently.
        let found = try await VirtualDisplayRegistration.lookup(
            current: { self.currentEpoch() == generation && self.displayID == identifier },
            read: {
                let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
                return content.displays.first { $0.displayID == identifier }
            }, delay: { try await Task.sleep(nanoseconds: 100_000_000) })
        guard let display = found else {
            throw StreamError.message("系統未回報新虛擬螢幕，已取消切換")
        }
        guard generation == currentEpoch(), identifier == displayID,
            !originalDisplays.contains(identifier), CGDisplayIsActive(identifier) != 0,
            CGDisplayIsBuiltin(identifier) == 0, CGMainDisplayID() == originalMain,
            CGDisplayIsInMirrorSet(identifier) == 0
        else { throw StreamError.message("延伸螢幕狀態已改變，已拒絕擷取") }
        let filter = SCContentFilter(display: display, excludingWindows: [])
        let config = SCStreamConfiguration()
        config.width = profile.width
        config.height = profile.pixelHeight
        // The virtual display already paces 60 Hz. A second interval gate can skip early refreshes.
        config.minimumFrameInterval = profile.fps == 60 ? .zero : CMTime(value: 1, timescale: Int32(profile.fps))
        // 0–255 keeps the darkest and brightest text steps a 16–235 picture merges.
        config.pixelFormat =
            profile.chroma444 == true
            ? kCVPixelFormatType_32BGRA
            : profile.fullRange == true
                ? kCVPixelFormatType_420YpCbCr8BiPlanarFullRange : kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
        if profile.chroma444 == true { try makeSharpTransfer() }
        config.colorMatrix = kCVImageBufferYCbCrMatrix_ITU_R_709_2
        config.queueDepth = profile.fps == 60 ? 5 : 3
        config.showsCursor = capturesCursor
        let stream = SCStream(filter: filter, configuration: config, delegate: self)
        try stream.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
        // Low-latency rate control suits a live desktop. HEVC asks for it first and goes on without it
        // where the encoder refuses; H.264 has always had it.
        var session: VTCompressionSession?
        var result: OSStatus = -1
        // Low-latency rate control makes the encoder emit 4:2:0 even from 4:4:4 input.
        for lowLatency in profile.chroma444 == true ? [false] : [true, false] {
            result = VTCompressionSessionCreate(
                allocator: kCFAllocatorDefault, width: Int32(profile.width), height: Int32(profile.pixelHeight),
                codecType: profile.hevc ? kCMVideoCodecType_HEVC : kCMVideoCodecType_H264,
                encoderSpecification: [
                    kVTVideoEncoderSpecification_EnableHardwareAcceleratedVideoEncoder: true,
                    kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder: profile.hevc,
                    kVTVideoEncoderSpecification_EnableLowLatencyRateControl: lowLatency,
                ] as CFDictionary,
                imageBufferAttributes: nil, compressedDataAllocator: nil,
                outputCallback: Self.encoderOutput, refcon: Unmanaged.passUnretained(self).toOpaque(),
                compressionSessionOut: &session)
            if result == noErr || !profile.hevc { break }
        }
        guard result == noErr, let session else { throw StreamError.message("無法建立視訊編碼器") }
        encoder = session
        for (key, value) in [
            (kVTCompressionPropertyKey_RealTime, kCFBooleanTrue as CFTypeRef),
            (kVTCompressionPropertyKey_AllowFrameReordering, kCFBooleanFalse as CFTypeRef),
            (kVTCompressionPropertyKey_MaxKeyFrameInterval, NSNumber(value: keyFrameInterval)),
            // Ordered mode refreshes on the interval above. Compatibility mode stays all-IDR.
            (kVTCompressionPropertyKey_AverageBitRate, NSNumber(value: profile.bitrate)),
            (kVTCompressionPropertyKey_ExpectedFrameRate, NSNumber(value: profile.fps)),
            (kVTCompressionPropertyKey_ColorPrimaries, kCMFormatDescriptionColorPrimaries_ITU_R_709_2 as CFTypeRef),
            (kVTCompressionPropertyKey_TransferFunction, kCMFormatDescriptionTransferFunction_ITU_R_709_2 as CFTypeRef),
            (kVTCompressionPropertyKey_YCbCrMatrix, kCMFormatDescriptionYCbCrMatrix_ITU_R_709_2 as CFTypeRef),
        ]
            + (profile.chroma444 == true
                ? []
                : [
                    (
                        kVTCompressionPropertyKey_ProfileLevel,
                        (profile.hevc ? kVTProfileLevel_HEVC_Main_AutoLevel : kVTProfileLevel_H264_High_AutoLevel)
                            as CFTypeRef
                    )
                ])
        {
            guard VTSessionSetProperty(session, key: key, value: value) == noErr else {
                throw StreamError.message("無法設定視訊編碼參數")
            }
        }
        // Lower latency where the encoder supports it; an encoder that does not keeps its default.
        for (key, value) in Self.latencyHints + [
            (kVTCompressionPropertyKey_DataRateLimits, Self.dataRateLimits(bitrate: profile.bitrate))
        ] {
            _ = VTSessionSetProperty(session, key: key, value: value)
        }
        guard VTCompressionSessionPrepareToEncodeFrames(session) == noErr else {
            throw StreamError.message("無法準備視訊編碼器")
        }
        enable()
        setCapture(stream)
        try await stream.startCapture()
        if generation != currentEpoch() {
            try? await stream.stopCapture()
            throw StreamError.message("已取消舊串流請求")
        }
    }
    private static let encoderOutput: VTCompressionOutputCallback = { ref, frameRef, status, flags, sample in
        guard let ref else { return }
        let engine = Unmanaged<DisplayStreamEngine>.fromOpaque(ref).takeUnretainedValue()
        guard let finished = engine.frameGate.complete(UInt(bitPattern: frameRef)),
            finished.ticket.generation == engine.currentEpoch()
        else { return }
        let generation = finished.ticket.generation
        if status == noErr
            && (flags.contains(.frameDropped) || !engine.acceptsFrame(generation, ageMS: finished.ageMS))
        {
            engine.frameGate.recordResult(sent: false, ageMS: finished.ageMS)
            return
        }
        guard status == noErr, let sample else {
            engine.fail("視訊編碼失敗", generation: generation)
            return
        }
        engine.encoded(sample, generation: generation, ageMS: finished.ageMS)
    }
    /// At most 1.5 times the average bit rate in any one second, in bytes: a scroll then cannot
    /// burst far past what the link carries and fill the socket buffer.
    static func dataRateLimits(bitrate: Int) -> CFArray {
        [NSNumber(value: bitrate * 3 / 16), NSNumber(value: 1.0)] as CFArray
    }
    /// Each frame comes out as soon as it is encoded, and speed wins over quality when the
    /// encoder must choose: a late frame of a live desktop is worth less than a sharper one.
    static let latencyHints: [(CFString, CFTypeRef)] = [
        (kVTCompressionPropertyKey_MaxFrameDelayCount, NSNumber(value: 0)),
        (kVTCompressionPropertyKey_PrioritizeEncodingSpeedOverQuality, kCFBooleanTrue),
    ]
    private func acceptsFrame(_ generation: UInt, ageMS: Double) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return running && generation == epoch
            && (profile.inter == true || EncodedFrameGate.accepts(ageMS, first: nextFrame == 0))
    }
    private func currentEpoch() -> UInt {
        lock.lock()
        defer { lock.unlock() }
        return epoch
    }
    private func setCapture(_ stream: SCStream) {
        lock.lock()
        capture = stream
        lock.unlock()
    }
    private func matches(_ stream: SCStream) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return capture === stream
    }
    private func enable() {
        frameGate.reset()
        lock.lock()
        if activity == nil {
            activity = ProcessInfo.processInfo.beginActivity(
                options: [.userInitiatedAllowingIdleSystemSleep, .latencyCritical], reason: "ShareScreen live display")
        }
        running = true
        nextFrame = 0
        submitted = 0
        lock.unlock()
    }
    func stop(keepDisplay: Bool = false) {
        lock.lock()
        running = false
        let ending = activity
        activity = nil
        epoch += 1
        let previous = capture
        capture = nil
        lock.unlock()
        if let ending { ProcessInfo.processInfo.endActivity(ending) }
        if let previous { Task { try? await previous.stopCapture() } }
        queue.sync {
            tail = nil
            captureRevision &+= 1
            lastPTS = .invalid
            if let encoder { VTCompressionSessionInvalidate(encoder) }
            encoder = nil
            if let sharpTransfer { VTPixelTransferSessionInvalidate(sharpTransfer) }
            sharpTransfer = nil
            sharpPool = nil
        }
        writable = nil
        refreshRequested = nil
        frameGate.reset()
        if keepDisplay { return }
        if let displayHandle { ss_virtual_destroy(displayHandle) }
        displayHandle = nil
        displayID = 0
        originalDisplays = []
        originalMain = 0
    }
    deinit { stop() }
    func stream(_ stream: SCStream, didStopWithError error: Error) {
        guard matches(stream) else { return }
        fail("畫面擷取已停止：" + error.localizedDescription, source: stream)
    }
    func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard matches(stream), type == .screen, CMSampleBufferIsValid(sampleBuffer),
            let attachment = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, createIfNecessary: false)
                as? [[SCStreamFrameInfo: Any]],
            let raw = attachment.first?[.status] as? Int, SCFrameStatus(rawValue: raw) == .complete,
            let buffer = CMSampleBufferGetImageBuffer(sampleBuffer), encoder != nil
        else { return }
        guard CVPixelBufferGetWidth(buffer) == profile.width, CVPixelBufferGetHeight(buffer) == profile.pixelHeight
        else {
            fail("擷取影像尺寸與延伸桌面不符，已停止以避免縮放模糊", source: stream)
            return
        }
        lock.lock()
        let enabled = running
        let generation = epoch
        lock.unlock()
        guard enabled else { return }
        let time = CMSampleBufferGetPresentationTimeStamp(sampleBuffer)
        guard let buffer = sharpTransfer == nil ? buffer : sharpPicture(buffer) else {
            fail("無法把畫面轉成 4:4:4", source: stream)
            return
        }
        captureRevision &+= 1
        let revision = captureRevision
        if profile.inter == true { tail = (buffer, time) }
        let accepted = submitSurface(buffer, time: time, generation: generation)
        if profile.inter == true && (profile.hevc || !accepted) {
            // Some HEVC MFTs keep one picture until the next input. Flush on idle,
            // including a static first screen. A newer capture supersedes this task.
            flushOnIdle(
                revision: revision, generation: generation, remaining: profile.hevc && !accepted ? 2 : 1, attempts: 6)
        } else {
            tail = nil
        }
    }
    /// One frame interval, at least 16 ms: long enough that a new capture usually supersedes the
    /// flush, short enough that the last picture of a gesture is not held back 65 ms.
    static func flushDelayMS(fps: Int) -> Int { max(16, 1000 / max(1, fps)) }
    private func flushOnIdle(revision: UInt64, generation: UInt, remaining: Int, attempts: Int) {
        queue.asyncAfter(deadline: .now() + .milliseconds(Self.flushDelayMS(fps: profile.fps))) { [weak self] in
            guard let self, self.captureRevision == revision, self.currentEpoch() == generation, let tail = self.tail
            else { return }
            let sent = self.submitSurface(tail.buffer, time: tail.time, generation: generation)
            let next = remaining - (sent ? 1 : 0)
            if next > 0 && attempts > 1 {
                self.flushOnIdle(revision: revision, generation: generation, remaining: next, attempts: attempts - 1)
            } else {
                self.tail = nil
            }
        }
    }
    private func submitSurface(_ buffer: CVPixelBuffer, time: CMTime, generation: UInt) -> Bool {
        guard let encoder else { return false }
        // Skip before encoding, never after a reference has been generated.
        if profile.inter == true && writable?() == false {
            frameGate.recordBackpressure()
            return false
        }
        guard let token = frameGate.acquire(generation: generation) else { return false }
        let pts = Self.monotonicTime(time, after: lastPTS, fps: profile.fps)
        lastPTS = pts
        let requested = refreshRequested?() == true
        if requested { frameGate.recordRefreshRequest() }
        let refresh = submitted % UInt64(keyFrameInterval) == 0 || requested
        submitted &+= 1
        let result = VTCompressionSessionEncodeFrame(
            encoder, imageBuffer: buffer, presentationTimeStamp: pts,
            duration: CMTime(value: 1, timescale: Int32(profile.fps)),
            frameProperties: refresh ? [kVTEncodeFrameOptionKey_ForceKeyFrame: true] as CFDictionary : nil,
            sourceFrameRefcon: UnsafeMutableRawPointer(bitPattern: token), infoFlagsOut: nil)
        if result != noErr {
            _ = frameGate.complete(token)
            fail("視訊影格編碼失敗", generation: generation)
        }
        return result == noErr
    }
    private func makeSharpTransfer() throws {
        var transfer: VTPixelTransferSession?
        guard VTPixelTransferSessionCreate(allocator: nil, pixelTransferSessionOut: &transfer) == noErr,
            let transfer
        else { throw StreamError.message("無法建立 4:4:4 轉換") }
        for (key, value) in [
            (kVTPixelTransferPropertyKey_DestinationYCbCrMatrix, kCVImageBufferYCbCrMatrix_ITU_R_709_2),
            (kVTPixelTransferPropertyKey_DestinationColorPrimaries, kCVImageBufferColorPrimaries_ITU_R_709_2),
            (kVTPixelTransferPropertyKey_DestinationTransferFunction, kCVImageBufferTransferFunction_ITU_R_709_2),
        ] {
            _ = VTSessionSetProperty(transfer, key: key, value: value)
        }
        var pool: CVPixelBufferPool?
        let attributes: [CFString: Any] = [
            kCVPixelBufferPixelFormatTypeKey: Self.sharpFormat(fullRange: profile.fullRange == true),
            kCVPixelBufferWidthKey: profile.width, kCVPixelBufferHeightKey: profile.pixelHeight,
            kCVPixelBufferIOSurfacePropertiesKey: [:] as CFDictionary,
        ]
        guard CVPixelBufferPoolCreate(nil, nil, attributes as CFDictionary, &pool) == kCVReturnSuccess, let pool
        else {
            VTPixelTransferSessionInvalidate(transfer)
            throw StreamError.message("無法建立 4:4:4 轉換")
        }
        queue.sync {
            sharpTransfer = transfer
            sharpPool = pool
        }
    }
    /// chroma_format_idc from an HEVC format description: 1 is 4:2:0, 3 is 4:4:4.
    static func chromaFormat(_ format: CMFormatDescription) -> Int? {
        guard
            let atoms = CMFormatDescriptionGetExtension(
                format, extensionKey: kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms) as? [String: Any],
            let record = atoms["hvcC"] as? Data, record.count > 16
        else { return nil }
        return Int(record[record.startIndex + 16] & 3)
    }
    static func sharpFormat(fullRange: Bool) -> OSType {
        fullRange ? kCVPixelFormatType_444YpCbCr8BiPlanarFullRange : kCVPixelFormatType_444YpCbCr8BiPlanarVideoRange
    }
    /// The captured BGRA picture in 4:4:4 YCbCr, on the capture queue.
    private func sharpPicture(_ source: CVPixelBuffer) -> CVPixelBuffer? {
        guard let sharpTransfer, let sharpPool else { return nil }
        var target: CVPixelBuffer?
        guard CVPixelBufferPoolCreatePixelBuffer(nil, sharpPool, &target) == kCVReturnSuccess, let target,
            VTPixelTransferSessionTransferImage(sharpTransfer, from: source, to: target) == noErr
        else { return nil }
        return target
    }
    static func monotonicTime(_ time: CMTime, after previous: CMTime, fps: Int) -> CMTime {
        guard previous.isValid && time <= previous else { return time }
        return CMTimeAdd(previous, CMTime(value: 1, timescale: Int32(fps)))
    }
    private func encoded(_ sample: CMSampleBuffer, generation: UInt, ageMS: Double) {
        guard let format = CMSampleBufferGetFormatDescription(sample), let buffer = CMSampleBufferGetDataBuffer(sample)
        else {
            fail("編碼影格缺少資料", generation: generation)
            return
        }
        // The receiver was told 4:4:4; a 4:2:0 picture must not reach it under that label.
        if profile.chroma444 == true && Self.chromaFormat(format) != 3 {
            fail("編碼器沒有輸出 4:4:4，改用一般 HEVC", generation: generation)
            return
        }
        var annex = Data()
        let parameterSet =
            profile.hevc
            ? CMVideoFormatDescriptionGetHEVCParameterSetAtIndex : CMVideoFormatDescriptionGetH264ParameterSetAtIndex
        let attachments =
            CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false) as? [[CFString: Any]]
        let sync = attachments?.first?[kCMSampleAttachmentKey_NotSync] as? Bool != true
        if sync || profile.inter != true {
            for index in 0..<(profile.hevc ? 3 : 2) {
                var ptr: UnsafePointer<UInt8>?
                var size = 0
                var count = 0
                var header: Int32 = 0
                guard
                    parameterSet(format, index, &ptr, &size, &count, &header) == noErr, header == 4, let ptr,
                    size > 0
                else {
                    fail("缺少視訊 SPS/PPS", generation: generation)
                    return
                }
                annex.append(contentsOf: [0, 0, 0, 1])
                annex.append(ptr, count: size)
            }
        }
        let length = CMBlockBufferGetDataLength(buffer)
        guard length > 0, length <= 6 * 1024 * 1024 else {
            fail("視訊影格過大", generation: generation)
            return
        }
        annex.reserveCapacity(annex.count + length)
        guard Self.appendAnnexB(from: buffer, length: length, to: &annex) else {
            fail("視訊影格格式無效", generation: generation)
            return
        }
        lock.lock()
        guard running && epoch == generation else {
            lock.unlock()
            return
        }
        nextFrame += 1
        let frame = nextFrame
        let callback = frameCallback
        lock.unlock()
        let handOff = DispatchTime.now().uptimeNanoseconds
        let sent = callback?(annex, frame) == true
        let sendMS = Double(DispatchTime.now().uptimeNanoseconds - handOff) / 1_000_000
        guard currentEpoch() == generation else { return }
        frameGate.recordResult(sent: sent, ageMS: ageMS, sendMS: sendMS)
        if !sent { fail("影像傳輸已中斷", generation: generation) }
    }
    /// Annex B for a whole AVCC payload; nil when it is empty or a length runs past the end.
    static func annexB(_ avcc: Data) -> Data? {
        var result = Data()
        guard !avcc.isEmpty, avcc.withUnsafeBytes({ appendAnnexB($0, to: &result) }) else { return nil }
        return result
    }
    /// Appends the encoder's payload as Annex B with one copy. A 4-byte AVCC length and a 4-byte
    /// start code have the same size, so the bytes go in as they are and each length is then
    /// overwritten with 00 00 00 01. A contiguous block buffer is read in place; only a block
    /// split over several memory blocks is gathered first.
    static func appendAnnexB(from buffer: CMBlockBuffer, length: Int, to annex: inout Data) -> Bool {
        var contiguous = 0
        var total = 0
        var pointer: UnsafeMutablePointer<CChar>?
        if CMBlockBufferGetDataPointer(
            buffer, atOffset: 0, lengthAtOffsetOut: &contiguous, totalLengthOut: &total, dataPointerOut: &pointer)
            == noErr, contiguous == length, total == length, let pointer
        {
            return appendAnnexB(UnsafeRawBufferPointer(start: pointer, count: length), to: &annex)
        }
        let start = annex.count
        annex.count += length
        let copied = annex.withUnsafeMutableBytes {
            CMBlockBufferCopyDataBytes(
                buffer, atOffset: 0, dataLength: length, destination: $0.baseAddress!.advanced(by: start))
        }
        guard copied == noErr, rewriteLengths(in: &annex, from: start) else {
            annex.count = start
            return false
        }
        return true
    }
    static func appendAnnexB(_ avcc: UnsafeRawBufferPointer, to annex: inout Data) -> Bool {
        let start = annex.count
        annex.append(contentsOf: avcc)
        guard rewriteLengths(in: &annex, from: start) else {
            annex.count = start
            return false
        }
        return true
    }
    /// Replaces each 4-byte big-endian NAL length after `start` with a start code. False when a
    /// length is zero, runs past the end, or a header is cut short.
    private static func rewriteLengths(in data: inout Data, from start: Int) -> Bool {
        data.withUnsafeMutableBytes { raw in
            let bytes = raw.bindMemory(to: UInt8.self)
            var offset = start
            guard offset < bytes.count else { return false }
            while offset < bytes.count {
                guard bytes.count - offset >= 4 else { return false }
                let size =
                    Int(bytes[offset]) << 24 | Int(bytes[offset + 1]) << 16 | Int(bytes[offset + 2]) << 8
                    | Int(bytes[offset + 3])
                guard size > 0, size <= bytes.count - offset - 4 else { return false }
                bytes[offset] = 0
                bytes[offset + 1] = 0
                bytes[offset + 2] = 0
                bytes[offset + 3] = 1
                offset += 4 + size
            }
            return true
        }
    }
    private func fail(_ message: String, generation expected: UInt? = nil, source: SCStream? = nil) {
        lock.lock()
        guard (expected == nil || expected == epoch), (source == nil || source === capture) else {
            lock.unlock()
            return
        }
        let enabled = running
        let generation = epoch
        running = false
        lock.unlock()
        if enabled {
            DispatchQueue.main.async { [weak self] in
                guard let self, self.currentEpoch() == generation else { return }
                self.onError?(message)
            }
        }
    }
    enum StreamError: LocalizedError {
        case message(String)
        var errorDescription: String? {
            if case .message(let m) = self { return m }
            return nil
        }
    }
}
