import XCTest

@testable import ShareScreenApp

final class InputContinuityTests: XCTestCase {
    func testZeroPointContinuousEventCannotBecomeCoarseLineBurst() {
        var scale = InputMotionScale()
        XCTAssertEqual(scale.scroll(horizontal: false, continuous: true, points: 0, lines: 1, gain: 0.5), 0)
        XCTAssertEqual(scale.scroll(horizontal: true, continuous: true, points: 0, lines: -1, gain: 0.5), 0)
        XCTAssertEqual(scale.scroll(horizontal: false, continuous: false, points: 0, lines: 1, gain: 0.5), 60)
    }
    func testContinuousScrollIsDistributedAndConservesBothAxes() {
        var delivery = ContinuousScrollDelivery()
        delivery.append(x: -6, y: 12, at: 0)
        let first = delivery.drain(at: 0.008)
        let second = delivery.drain(at: 0.016)
        XCTAssertEqual(first.x, -3)
        XCTAssertEqual(first.y, 6)
        XCTAssertEqual(second.x, -3)
        XCTAssertEqual(second.y, 6)
        XCTAssertEqual(delivery.drain(at: 1).y, 0)
    }
    func testIrregularCadenceAndSubunitsDoNotChangeTotalDistance() {
        var delivery = ContinuousScrollDelivery()
        var total: Int64 = 0
        for index in 0..<100 {
            let now = Double(index) * 0.007
            delivery.append(x: 0, y: index % 2 == 0 ? 1 : 2, at: now)
            total += delivery.drain(at: now + 0.003).y
        }
        total += delivery.drain(at: 1).y
        XCTAssertEqual(total, 150)
        XCTAssertEqual(delivery.drain(at: 2).y, 0)
    }
    func testOwnershipResetNeverScrollsTheNextComputerOrWindow() {
        var delivery = ContinuousScrollDelivery()
        delivery.append(x: 12, y: 36, at: 0)
        delivery.reset()
        let after = delivery.drain(at: 1)
        XCTAssertEqual(after.x, 0)
        XCTAssertEqual(after.y, 0)
    }
    func testBurstQueueAndOutputAreBoundedWithoutLosingDistance() {
        var delivery = ContinuousScrollDelivery()
        for _ in 0..<100 { delivery.append(x: 0, y: 12_000, at: 0) }
        var total: Int64 = 0
        for _ in 0..<101 {
            let step = delivery.drain(at: 1).y
            XCTAssertLessThanOrEqual(step, 12_000)
            total += step
        }
        XCTAssertEqual(total, 1_200_000)
    }
    func testTapRetriesAreLimitedAndNeverOverrideSecurityOrPermissions() {
        var budget = EventTapRecoveryBudget()
        XCTAssertFalse(budget.allow(at: 0, trusted: true, secure: true))
        XCTAssertFalse(budget.allow(at: 0, trusted: false, secure: false))
        for time in [0.0, 1, 2] { XCTAssertTrue(budget.allow(at: time, trusted: true, secure: false)) }
        XCTAssertFalse(budget.allow(at: 3, trusted: true, secure: false))
        XCTAssertTrue(budget.allow(at: 10, trusted: true, secure: false))
    }
    func testInputPauseKeepsTheAuthenticatedConnectionAndExtension() {
        let app = RemoteLayoutTests().makeState()
        app.connectionState = "connected"
        app.videoPhase = "active"
        app.controlling = true
        app.remoteOwnership = true
        app.handleInputStop(reason: "系統暫停擷取", disposition: .pause)
        XCTAssertFalse(app.controlling)
        XCTAssertFalse(app.remoteOwnership)
        XCTAssertEqual(app.connectionState, "connected")
        XCTAssertEqual(app.videoPhase, "active")
        XCTAssertEqual(app.connectionMessage, "系統暫停擷取")
    }
    func testDelayedEmergencyStopCannotDisconnectANewerControlLifetime() {
        let app = RemoteLayoutTests().makeState()
        app.handleInputStop(reason: "已緊急停止", disposition: .disconnect)
        app.stopControl()  // Invalidate the old callback before reconnecting.
        app.connectionState = "connected"
        let done = expectation(description: "queued stop handled")
        DispatchQueue.main.async {
            XCTAssertEqual(app.connectionState, "connected")
            done.fulfill()
        }
        wait(for: [done], timeout: 1)
    }
    func testEmergencyStopStillDisconnectsTheCurrentLifetime() {
        let app = RemoteLayoutTests().makeState()
        app.connectionState = "connected"
        app.handleInputStop(reason: "已緊急停止", disposition: .disconnect)
        let done = expectation(description: "emergency teardown")
        DispatchQueue.main.async {
            XCTAssertEqual(app.connectionState, "disconnected")
            done.fulfill()
        }
        wait(for: [done], timeout: 1)
    }
}

extension InputContinuityTests {
    func testScrollTimerSleepsOnlyAfterAllBoundedDeltasAreDelivered() {
        var delivery = ContinuousScrollDelivery()
        XCTAssertFalse(delivery.pending)
        delivery.append(x: 0, y: 0, at: 0)
        XCTAssertFalse(delivery.pending)
        delivery.append(x: 25001, y: -13000, at: 0)
        XCTAssertTrue(delivery.pending)
        let first = delivery.drain(at: 0.02)
        XCTAssertEqual(first.x, 12000)
        XCTAssertTrue(delivery.pending)
        let second = delivery.drain(at: 0.03)
        XCTAssertTrue(delivery.pending)
        let third = delivery.drain(at: 0.04)
        XCTAssertEqual(first.x + second.x + third.x, 25001)
        XCTAssertEqual(first.y + second.y + third.y, -13000)
        XCTAssertFalse(delivery.pending)
    }
}
