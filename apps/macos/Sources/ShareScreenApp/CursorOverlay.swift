import AppKit
import CoreGraphics

/// The Mac cursor on the extension is sent as position and picture on the control
/// channel and drawn by the receiver, instead of being captured into the video.
/// The cursor then moves at the rate of the mouse, not at the video frame rate,
/// and without the encode/decode delay.
enum CursorOverlay {
    /// Largest picture edge the protocol accepts.
    static let maxEdge = 48
    static let streamSize = CGSize(width: 1920, height: 1080)

    struct Picture: Equatable {
        let width: Int
        let height: Int
        let hotX: Int
        let hotY: Int
        /// Premultiplied BGRA, rows from the top.
        let bgra: Data
    }

    struct Position: Equatable {
        let x: Int32
        let y: Int32
    }

    /// Stream pixel under the cursor hot spot, or nil when the cursor is not on the display.
    static func position(location: CGPoint, display: CGRect) -> Position? {
        guard display.width > 0, display.height > 0, location.x.isFinite, location.y.isFinite,
            display.contains(location)
        else { return nil }
        // Multiply before dividing: dividing first loses a pixel to rounding on
        // some columns, which would repeat one position and skip the next.
        let x = ((location.x - display.minX) * streamSize.width / display.width).rounded(.down)
        let y = ((location.y - display.minY) * streamSize.height / display.height).rounded(.down)
        return Position(
            x: Int32(min(streamSize.width - 1, max(0, x))), y: Int32(min(streamSize.height - 1, max(0, y))))
    }

    /// Renders a cursor image for the stream. `scale` is stream pixels per display
    /// point. Pictures larger than the protocol allows are shrunk to fit, hot spot included.
    static func render(_ image: CGImage, pointSize: CGSize, hotSpot: CGPoint, scale: Double) -> Picture? {
        guard pointSize.width > 0, pointSize.height > 0, scale.isFinite, scale > 0 else { return nil }
        var factor = scale
        let longest = max(pointSize.width, pointSize.height) * factor
        if longest > Double(maxEdge) { factor *= Double(maxEdge) / longest }
        let width = min(maxEdge, max(1, Int((pointSize.width * factor).rounded(.up))))
        let height = min(maxEdge, max(1, Int((pointSize.height * factor).rounded(.up))))
        guard
            let context = CGContext(
                data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
                space: CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue)
        else { return nil }
        context.interpolationQuality = .high
        context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
        guard let base = context.data else { return nil }
        return Picture(
            width: width, height: height,
            hotX: min(width - 1, max(0, Int((hotSpot.x * factor).rounded(.down)))),
            hotY: min(height - 1, max(0, Int((hotSpot.y * factor).rounded(.down)))),
            bgra: Data(bytes: base, count: width * height * 4))
    }

    /// The cursor macOS is showing right now, whichever application set it.
    static func currentPicture(scale: Double) -> Picture? {
        guard let cursor = NSCursor.currentSystem else { return nil }
        var rect = CGRect(origin: .zero, size: cursor.image.size)
        guard let image = cursor.image.cgImage(forProposedRect: &rect, context: nil, hints: nil) else { return nil }
        return render(image, pointSize: cursor.image.size, hotSpot: cursor.hotSpot, scale: scale)
    }
}

/// Decides what to send: only changes, the picture before the position, a hide
/// when the cursor leaves. Single-threaded; its owner calls `poll` and `update`.
final class CursorOverlayTracker {
    /// Returns false when the update was not queued; it is then retried on the next step.
    var sendPosition: ((CursorOverlay.Position, Bool) -> Bool)?
    var sendPicture: ((CursorOverlay.Picture) -> Bool)?
    private let location: () -> CGPoint?
    private let display: () -> CGRect
    private let picture: (Double) -> CursorOverlay.Picture?
    private var sentPosition: CursorOverlay.Position?
    private var sentVisible = false
    private var sentPicture: CursorOverlay.Picture?
    private var polls = 0
    private(set) var isRunning = false
    /// True while Windows owns the pointer. The Mac cursor is then frozen and
    /// hidden wherever it left the Mac, which can be on the extension itself;
    /// drawing it there would show a cursor that no longer follows the hand.
    var suspended = false {
        didSet {
            guard suspended, suspended != oldValue, isRunning else { return }
            if sentVisible, let last = sentPosition, sendPosition?(last, false) == true { sentVisible = false }
        }
    }

    /// The picture is compared on every third poll.
    static let picturePolls = 3

    init(
        location: @escaping () -> CGPoint?, display: @escaping () -> CGRect,
        picture: @escaping (Double) -> CursorOverlay.Picture?
    ) {
        self.location = location
        self.display = display
        self.picture = picture
    }

    func start() {
        stop()
        isRunning = true
    }

    func stop() {
        if isRunning, sentVisible, let last = sentPosition { _ = sendPosition?(last, false) }
        isRunning = false
        suspended = false
        sentPosition = nil
        sentVisible = false
        sentPicture = nil
        polls = 0
    }

    /// Timer step: reads the cursor itself and also re-checks the picture.
    func poll() {
        guard isRunning else { return }
        step(at: suspended ? nil : location(), checkPicture: polls % Self.picturePolls == 0)
        polls &+= 1
    }

    /// Event step: the caller already knows where the cursor is. Sends the
    /// position at once; the picture is only checked when the cursor arrives.
    func update(location: CGPoint) {
        guard isRunning else { return }
        step(at: location, checkPicture: false)
    }

    /// Hide when the cursor left the display; otherwise send the picture if it
    /// changed and then the position if it changed.
    private func step(at point: CGPoint?, checkPicture: Bool) {
        // Retry the hide if it could not be queued when ownership changed.
        let point = suspended ? nil : point
        guard let point else {
            if sentVisible, let last = sentPosition, sendPosition?(last, false) == true { sentVisible = false }
            return
        }
        let bounds = display()
        guard let position = CursorOverlay.position(location: point, display: bounds) else {
            if sentVisible, let last = sentPosition, sendPosition?(last, false) == true { sentVisible = false }
            return
        }
        // Check the picture at once when the cursor arrives, then at the timer's lower rate.
        if !sentVisible || checkPicture {
            let scale = bounds.width > 0 ? Double(CursorOverlay.streamSize.width / bounds.width) : 1
            if let current = picture(scale), current != sentPicture, sendPicture?(current) == true {
                sentPicture = current
            }
        }
        guard position != sentPosition || !sentVisible else { return }
        if sendPosition?(position, true) == true {
            sentPosition = position
            sentVisible = true
        }
    }
}

/// Runs a tracker on its own queue. Returning the foreground after a
/// Windows -> Mac handoff blocks the main thread for about 50 ms; on the Mac's
/// own display macOS keeps drawing the cursor meanwhile, but the overlay cursor
/// on the extension is drawn from the positions sent here. On a private queue
/// it keeps moving whatever the main thread is doing.
final class CursorOverlaySender {
    /// Fallback sampling when no mouse event reports the position; events normally do.
    static let interval: TimeInterval = 1.0 / 120
    /// `NSCursor` is read on the main thread at this rate and handed to the queue.
    static let pictureInterval: TimeInterval = 1.0 / 20

    private final class PictureBox { var value: CursorOverlay.Picture? }
    private let queue = DispatchQueue(label: "sharescreen.cursor-overlay", qos: .userInteractive)
    private let tracker: CursorOverlayTracker
    private let box = PictureBox()
    private let display: () -> CGRect
    private let currentPicture: (Double) -> CursorOverlay.Picture?
    private let location: () -> CGPoint?
    private var suspended = false
    private var timer: DispatchSourceTimer?
    private var pictureTimer: Timer?

    /// `sendPosition` and `sendPicture` are called on the private queue.
    init(
        location: @escaping () -> CGPoint?, display: @escaping () -> CGRect,
        currentPicture: @escaping (Double) -> CursorOverlay.Picture? = CursorOverlay.currentPicture,
        sendPosition: @escaping (CursorOverlay.Position, Bool) -> Bool,
        sendPicture: @escaping (CursorOverlay.Picture) -> Bool
    ) {
        self.display = display
        self.currentPicture = currentPicture
        self.location = location
        tracker = CursorOverlayTracker(location: location, display: display, picture: { [box] _ in box.value })
        tracker.sendPosition = sendPosition
        tracker.sendPicture = sendPicture
    }

    convenience init(displayID: CGDirectDisplayID, channel: CursorChannel) {
        self.init(
            location: { CGEvent(source: nil)?.location }, display: { CGDisplayBounds(displayID) },
            sendPosition: { channel.position($0, visible: $1) }, sendPicture: { channel.picture($0) })
    }

    /// Call on the main thread.
    func start() {
        stop()
        refreshPicture()
        queue.async { [tracker] in tracker.start() }
        let timer = DispatchSource.makeTimerSource(queue: queue)
        timer.schedule(deadline: .now(), repeating: Self.interval, leeway: .milliseconds(1))
        timer.setEventHandler { [tracker] in tracker.poll() }
        timer.resume()
        self.timer = timer
        let pictures = Timer(timeInterval: Self.pictureInterval, repeats: true) { [weak self] _ in
            self?.refreshPicture()
        }
        RunLoop.main.add(pictures, forMode: .common)
        pictureTimer = pictures
    }

    /// Call on the main thread. Returns after the hide has been handed to the channel.
    func stop() {
        suspended = false
        pictureTimer?.invalidate()
        pictureTimer = nil
        timer?.cancel()
        timer = nil
        queue.sync { tracker.stop() }
    }

    /// The position of a mouse event, from the event tap.
    func update(location: CGPoint) {
        queue.async { [tracker] in tracker.update(location: location) }
    }

    /// True while Windows owns the pointer.
    func setSuspended(_ suspended: Bool) {
        self.suspended = suspended
        queue.async { [tracker] in tracker.suspended = suspended }
    }

    /// Waits until everything submitted so far has been processed. For tests.
    func flush() { queue.sync {} }

    func refreshPicture() {
        guard !suspended, let point = location() else { return }
        let bounds = display()
        guard bounds.contains(point) else { return }
        let scale = bounds.width > 0 ? Double(CursorOverlay.streamSize.width / bounds.width) : 1
        let picture = currentPicture(scale)
        queue.async { [box] in box.value = picture }
    }

    deinit {
        pictureTimer?.invalidate()
        timer?.cancel()
    }
}
