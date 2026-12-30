import AppKit
import SwiftUI

/// Something worth a short notice at the top of the main screen (0.15).
enum HUDEvent: Equatable {
    case pointerLock(locked: Bool, remote: Bool)
    case securePause
    case extendedDesktop(on: Bool)
    case emergencyStop

    var symbol: String {
        switch self {
        case .pointerLock(let locked, _): return locked ? "lock.fill" : "lock.open.fill"
        case .securePause: return "lock.shield"
        case .extendedDesktop(let on): return on ? "rectangle.on.rectangle" : "rectangle"
        case .emergencyStop: return "hand.raised.fill"
        }
    }
    var text: String {
        switch self {
        case .pointerLock(let locked, let remote):
            return locked ? (remote ? "游標鎖在對方" : "游標鎖在這台") : "游標已解鎖"
        case .securePause: return "安全輸入，已暫停"
        case .extendedDesktop(let on): return on ? "延伸桌面已開啟" : "延伸桌面已關閉"
        case .emergencyStop: return "已停止並釋放輸入"
        }
    }
    /// Which stop reasons get a notice.
    static func forStop(reason: String) -> Self? {
        if reason == EnvironmentStop.secureInput.reason { return .securePause }
        if reason.hasPrefix(RemoteInputController.emergencyReason) { return .emergencyStop }
        return nil
    }
}

/// A panel that never becomes key or main and lets every click through, so it cannot take
/// focus from the app in front or change what the event tap sees.
final class PassThroughPanel: NSPanel {
    init(size: CGSize) {
        super.init(
            contentRect: CGRect(origin: .zero, size: size), styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered, defer: true)
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        ignoresMouseEvents = true
        hidesOnDeactivate = false
        isReleasedWhenClosed = false
        level = .statusBar
        collectionBehavior = [.canJoinAllSpaces, .transient, .ignoresCycle, .fullScreenAuxiliary]
    }
    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }
}

/// The capsule shown for 1.5 seconds at the top centre of the main screen.
/// Used on the main thread only.
final class StatusHUD {
    static let duration: TimeInterval = 1.5
    private var panel: PassThroughPanel?
    private var hide: DispatchWorkItem?
    private(set) var shown: HUDEvent?

    var reduceMotion: Bool { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }

    func show(_ event: HUDEvent) {
        let view = NSHostingView(rootView: HUDCapsule(event: event))
        let size = view.fittingSize
        let panel = panel ?? PassThroughPanel(size: size)
        self.panel = panel
        panel.contentView = view
        let screen = NSScreen.screens.first?.visibleFrame ?? .zero
        panel.setFrame(
            CGRect(
                x: screen.midX - size.width / 2, y: screen.maxY - size.height - 24, width: size.width,
                height: size.height),
            display: true)
        shown = event
        hide?.cancel()
        panel.alphaValue = reduceMotion ? 1 : 0
        panel.orderFrontRegardless()
        if !reduceMotion {
            NSAnimationContext.runAnimationGroup {
                $0.duration = 0.15
                panel.animator().alphaValue = 1
            }
        }
        let work = DispatchWorkItem { [weak self] in self?.dismiss() }
        hide = work
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.duration, execute: work)
    }
    func dismiss() {
        hide?.cancel()
        hide = nil
        shown = nil
        guard let panel else { return }
        if reduceMotion {
            panel.orderOut(nil)
        } else {
            NSAnimationContext.runAnimationGroup({
                $0.duration = 0.15
                panel.animator().alphaValue = 0
            }) {
                if self.shown == nil { panel.orderOut(nil) }
            }
        }
    }
    var panelForTests: PassThroughPanel? { panel }
}

private struct HUDCapsule: View {
    let event: HUDEvent
    var body: some View {
        Label(event.text, systemImage: event.symbol)
            .font(.callout)
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
            .background(.regularMaterial, in: Capsule())
            .overlay(Capsule().strokeBorder(Color.primary.opacity(0.12)))
            .padding(4)
    }
}

/// A 280 ms ring where the pointer lands back on the Mac. Skipped when Reduce Motion is on.
/// Used on the main thread only.
final class CursorRipple {
    static let duration: CFTimeInterval = 0.28
    static let size: CGFloat = 72
    private var panel: PassThroughPanel?

    /// `point` is in global display coordinates (top-left origin), as the event tap reports it.
    func play(at point: CGPoint) {
        guard !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion else { return }
        let height = NSScreen.screens.first?.frame.height ?? 0
        let centre = CGPoint(x: point.x, y: height - point.y)
        let panel = panel ?? PassThroughPanel(size: CGSize(width: Self.size, height: Self.size))
        self.panel = panel
        panel.setFrame(
            CGRect(x: centre.x - Self.size / 2, y: centre.y - Self.size / 2, width: Self.size, height: Self.size),
            display: false)
        let host = NSView(frame: CGRect(x: 0, y: 0, width: Self.size, height: Self.size))
        host.wantsLayer = true
        let ring = CAShapeLayer()
        ring.frame = host.bounds
        ring.path = CGPath(ellipseIn: host.bounds.insetBy(dx: 4, dy: 4), transform: nil)
        ring.fillColor = nil
        ring.strokeColor = NSColor.controlAccentColor.cgColor
        ring.lineWidth = 2
        host.layer?.addSublayer(ring)
        panel.contentView = host
        panel.alphaValue = 1
        panel.orderFrontRegardless()
        let scale = CABasicAnimation(keyPath: "transform.scale")
        scale.fromValue = 0.3
        scale.toValue = 1
        let fade = CABasicAnimation(keyPath: "opacity")
        fade.fromValue = 0.9
        fade.toValue = 0
        let group = CAAnimationGroup()
        group.animations = [scale, fade]
        group.duration = Self.duration
        group.timingFunction = CAMediaTimingFunction(name: .easeOut)
        ring.opacity = 0
        ring.add(group, forKey: "ripple")
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.duration) { [weak panel] in panel?.orderOut(nil) }
    }
}
