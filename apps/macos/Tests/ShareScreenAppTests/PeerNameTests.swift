import Foundation
import XCTest

@testable import ShareScreenApp

final class PeerNameTests: XCTestCase {
    func testNamesOnlyTheReportedPlatform() {
        XCTAssertEqual(PeerName.label(platform: "windows"), "Windows")
        XCTAssertEqual(PeerName.label(platform: "macos"), "對方 Mac")
        XCTAssertEqual(PeerName.label(platform: nil), "對方電腦")
        XCTAssertEqual(PeerName.label(platform: "linux"), "對方電腦")
    }
}

final class DiscoveredPlatformTests: XCTestCase {
    private func address() -> Data {
        var socket = sockaddr_in()
        socket.sin_family = sa_family_t(AF_INET)
        socket.sin_port = UInt16(53001).bigEndian
        socket.sin_addr.s_addr = inet_addr("192.168.1.9")
        return withUnsafeBytes(of: &socket) { Data($0) }
    }
    func testKnownOSHintIsKeptAndUnknownIsDropped() {
        let fp = Data(String(repeating: "a", count: 64).utf8)
        let mac = NetService.data(fromTXTRecord: ["fp": fp, "os": Data("macos".utf8)])
        XCTAssertEqual(DiscoveredWindows.from(name: "m", txt: mac, addresses: [address()])?.platform, "macos")
        let odd = NetService.data(fromTXTRecord: ["fp": fp, "os": Data("<b>".utf8)])
        XCTAssertNil(DiscoveredWindows.from(name: "o", txt: odd, addresses: [address()])?.platform)
        let old = NetService.data(fromTXTRecord: ["fp": fp])
        XCTAssertNil(DiscoveredWindows.from(name: "w", txt: old, addresses: [address()])?.platform)
        XCTAssertEqual(PeerName.platformName("macos"), "Mac")
    }
}

final class MacExtensionTests: XCTestCase {
    func testAMacControllerExtendsTheDesktopAndOthersShareAWindow() {
        XCTAssertEqual(WindowsViewer.Presentation.forController(platform: "macos"), .fullScreen)
        XCTAssertEqual(WindowsViewer.Presentation.forController(platform: "windows"), .window)
        XCTAssertEqual(WindowsViewer.Presentation.forController(platform: nil), .window)
    }
    func testAMacReceiverIsOfferedOnlyWhatItDecodes() {
        // What a Mac receiver declares (host.rs Frames): JPEG and 1080p30 low-latency H.264.
        let mac = PeerVideoCapabilities(
            codecs: ["jpeg", "h264_inter"], max_width: 1920, max_height: 1080, max_fps: 30, color_ranges: ["studio"])
        let wanted = StreamProfile(height: 2160, fps: 60, hevc: true, adaptive: true, inter: nil)
        XCTAssertEqual(wanted.candidates(receiver: mac), [StreamProfile.macReceiver])
        XCTAssertEqual(StreamProfile.macReceiver.width, 1920)
        XCTAssertEqual(StreamProfile.macReceiver.inter, true)
        XCTAssertFalse(StreamProfile.macReceiver.hevc)
        XCTAssertEqual(wanted.candidates(receiver: PeerVideoCapabilities(codecs: ["jpeg"])), [])
        XCTAssertEqual(wanted.candidates(receiver: QualityTests.windows).first?.hevc, true)
    }
}
