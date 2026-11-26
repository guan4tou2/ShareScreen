// ConfigStore 與 LayoutState 的單元測試。
// 執行：cd apps/macos && swift test
import XCTest

@testable import ShareScreenApp

final class ConfigStoreTests: XCTestCase {
    private func tmpStore(_ tag: String) -> ConfigStore {
        let dir = NSTemporaryDirectory() + "/ShareScreenTests-\(tag)-\(UUID().uuidString)"
        return ConfigStore(directory: dir)
    }

    private let layoutJSON =
        "{\"blocks\":[{\"id\":\"mac\",\"x\":0,\"y\":0,\"width\":1512,\"height\":982,\"ppi\":200,\"dell\":false,\"name\":\"Mac\"}]}"

    func testSaveThenLoadRoundtrip() throws {
        var store = tmpStore("roundtrip")
        var cfg = StoredConfigV1()
        cfg.layout = layoutJSON
        cfg.savedAt = 1_700_000_000_123
        let path = try store.save(cfg)
        XCTAssertTrue(path.hasSuffix("config-v1.json"), "存檔路徑錯誤：\(path)")
        let loaded = store.load()
        guard case let .found(read) = loaded else {
            return XCTFail("應讀回已保存設定，實際：\(loaded)")
        }
        XCTAssertEqual(read.layout, cfg.layout)
        XCTAssertEqual(read.savedAt, cfg.savedAt)
        XCTAssertEqual(read.version, 1)
    }

    func testLoadMissing() {
        let store = tmpStore("missing")
        XCTAssertEqual(store.load(), .missing)
    }

    func testCorruptDetectedWithReason() {
        var store = tmpStore("corrupt")
        try? ConfigStore.ensureDir(store.directory)
        try? "not json at all {{{".write(toFile: store.fileURL.path, atomically: true, encoding: .utf8)
        guard case let .corrupt(m) = store.load() else {
            return XCTFail("應辨識為破損")
        }
        XCTAssertFalse(m.isEmpty)
        // 安全回復可救
        XCTAssertNoThrow(try store.restoreSafeDefault(layoutJSON: layoutJSON))
        guard case .found = store.load() else {
            return XCTFail("安全回復後應可讀取")
        }
    }

    func testAtomicSaveOverwritesPrevious() throws {
        var store = tmpStore("atomic")
        var cfgA = StoredConfigV1()
        cfgA.layout = "{\"v\":\"A\"}"
        var cfgB = StoredConfigV1()
        cfgB.layout = "{\"v\":\"B\"}"
        try store.save(cfgA)
        try store.save(cfgB)
        guard case let .found(read) = store.load() else { return XCTFail("讀取失敗") }
        XCTAssertEqual(read.layout, "{\"v\":\"B\"}")
        // 目錄中不應殘留 tmp
        let contents = try FileManager.default.contentsOfDirectory(atPath: store.directory)
        XCTAssertTrue(contents.filter { $0.contains(".tmp.") }.isEmpty, "tmp 殘留：\(contents)")
    }

    func testEnvVarPathUsedByDefaultDirectory() {
        let dir = NSTemporaryDirectory() + "/ss-envtest-\(UUID().uuidString)"
        setenv("SHARESCREEN_CONFIG_PATH", dir, 1)
        defer { unsetenv("SHARESCREEN_CONFIG_PATH") }
        XCTAssertEqual(ConfigStore.defaultDirectory(), dir)
    }
}

final class LayoutStateTests: XCTestCase {
    private let applied = "{\"blocks\":[{\"id\":\"mac\",\"x\":0}]}"
    private let editing = "{\"blocks\":[{\"id\":\"mac\",\"x\":400}]}"
    private let defaultLayout = "{\"blocks\":[{\"id\":\"mac\",\"x\":1512}]}"

    func testCancelReturnsToBaseline() {
        var l = LayoutState(baseline: applied, working: editing)
        l.cancel()
        XCTAssertEqual(l.working, applied)
    }

    func testRestoreDefaultKeepsBaselineSoCancelReturnsApplied() {
        var l = LayoutState(baseline: applied, working: editing)
        l.restoreDefault(defaultLayout)
        XCTAssertEqual(l.working, defaultLayout, "還原預設應只改 working")
        XCTAssertEqual(l.baseline, applied, "還原預設不得改 baseline")
        l.cancel()
        XCTAssertEqual(l.working, applied, "取消應回先前套用值")
    }

    func testCommitUpdatesBaseline() {
        var l = LayoutState(baseline: applied, working: editing)
        l.commit()
        XCTAssertEqual(l.baseline, editing)
        l.cancel()
        XCTAssertEqual(l.working, editing)
    }
}
