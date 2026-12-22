// swift-tools-version:5.9
// ShareScreen macOS 選單列 app。連結 sharescreen-core（C ABI，FFI）與
// sharescreen_macos（顯示偵測 C ABI）；兩者由 scripts/verify.sh 預先編譯至
// ../../target/release。
import PackageDescription

let package = Package(
    name: "ShareScreenApp",
    platforms: [.macOS(.v13)],
    targets: [
        // C declarations of the Rust static libraries; the linker settings below provide them.
        .target(name: "ShareScreenFFI", path: "Sources/ShareScreenFFI", publicHeadersPath: "include"),
        .target(
            name: "VirtualDisplayBridge", path: "Sources/VirtualDisplayBridge", publicHeadersPath: "include",
            cSettings: [.unsafeFlags(["-fobjc-arc"])]),
        .executableTarget(
            name: "ShareScreenApp",
            dependencies: ["VirtualDisplayBridge", "ShareScreenFFI"],
            path: "Sources/ShareScreenApp",
            // 以 static archives 綁定 → binary 自帶核心，不需 rpath。
            linkerSettings: [
                .unsafeFlags([
                    "-Xlinker", "../../target/release/libsharescreen_core.a",
                    "-Xlinker", "../../target/release/libsharescreen_macos.a",
                    "-Xlinker", "../../target/release/libsharescreen_session.a",
                ]),
                .linkedFramework("Security"),
                .linkedFramework("SystemConfiguration"),
                .linkedFramework("Carbon"),
            ]
        ),
        .testTarget(
            name: "ShareScreenAppTests",
            dependencies: ["ShareScreenApp"],
            path: "Tests/ShareScreenAppTests",
            exclude: ["Fixtures"]
        ),
    ]
)
