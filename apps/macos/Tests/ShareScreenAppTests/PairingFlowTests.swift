import XCTest

@testable import ShareScreenApp

final class PairingFlowTests: XCTestCase {
    func testConnectsOnlyWhenIdleWithAKnownAddress() {
        XCTAssertTrue(PairingFlow.connectsAfterPairing(address: "192.168.1.20:47000", state: "disconnected"))
        XCTAssertTrue(PairingFlow.connectsAfterPairing(address: "192.168.1.20:47000", state: "error"))
        XCTAssertFalse(PairingFlow.connectsAfterPairing(address: "  ", state: "disconnected"))
        XCTAssertFalse(PairingFlow.connectsAfterPairing(address: "192.168.1.20:47000", state: "connected"))
        XCTAssertFalse(PairingFlow.connectsAfterPairing(address: "192.168.1.20:47000", state: "connecting"))
    }
}

final class PairingGuideTests: XCTestCase {
    func testStepFollowsWhatIsMissing() {
        XCTAssertEqual(PairingGuide.current(hasAddress: false, phase: "idle"), .chooseDevice)
        XCTAssertEqual(PairingGuide.current(hasAddress: true, phase: "idle"), .enterCode)
        XCTAssertEqual(PairingGuide.current(hasAddress: true, phase: "error"), .enterCode)
        XCTAssertEqual(PairingGuide.current(hasAddress: true, phase: "waiting_approval"), .approve)
    }
    func testSubmitsOnlyACompleteCodeOnce() {
        XCTAssertTrue(PairingGuide.submits(code: "123456", hasAddress: true, phase: "idle"))
        XCTAssertTrue(PairingGuide.submits(code: "123456", hasAddress: true, phase: "error"))
        XCTAssertFalse(PairingGuide.submits(code: "12345", hasAddress: true, phase: "idle"))
        XCTAssertFalse(PairingGuide.submits(code: "12345a", hasAddress: true, phase: "idle"))
        XCTAssertFalse(PairingGuide.submits(code: "123456", hasAddress: false, phase: "idle"))
        XCTAssertFalse(PairingGuide.submits(code: "123456", hasAddress: true, phase: "connecting"))
    }
    func testChoosesTheOnlyDeviceButNeverOverridesAChoice() {
        XCTAssertEqual(PairingGuide.onlyChoice(["a"], hasAddress: false), "a")
        XCTAssertNil(PairingGuide.onlyChoice(["a", "b"], hasAddress: false))
        XCTAssertNil(PairingGuide.onlyChoice(["a"], hasAddress: true))
        XCTAssertNil(PairingGuide.onlyChoice([String](), hasAddress: false))
    }

    func testOnlyTheFirstPairedDeviceTurnsOnAutomaticConnection() {
        XCTAssertTrue(PairingFlow.enablesAutomaticConnection(pairedBefore: 0))
        XCTAssertFalse(PairingFlow.enablesAutomaticConnection(pairedBefore: 1))
    }
}
