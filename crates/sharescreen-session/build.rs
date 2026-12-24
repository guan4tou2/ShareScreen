fn main() {
    let version_file = std::path::PathBuf::from(
        std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"),
    )
    .join("../../VERSION");
    let version = std::fs::read_to_string(&version_file).expect("VERSION");
    let version = version.trim();
    assert!(
        version.len() < 32
            && version.split('.').count() == 3
            && version
                .split('.')
                .all(|p| !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit()))
    );
    println!("cargo:rerun-if-changed={}", version_file.display());
    println!("cargo:rustc-env=SHARESCREEN_APP_VERSION={version}");
    // Set by scripts/build_all.sh for the Mac app and the Windows installer it carries, so
    // both report the same build; see peer_update.rs.
    println!("cargo:rerun-if-env-changed=SHARESCREEN_BUILD_ID");
    let build = std::env::var("SHARESCREEN_BUILD_ID").unwrap_or_default();
    assert!(
        build.len() <= 64
            && build
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-'),
        "invalid SHARESCREEN_BUILD_ID"
    );
    println!("cargo:rustc-env=SHARESCREEN_BUILD_ID={build}");
    cc::Build::new()
        .file("c/abi_check.c")
        .include("include")
        .warnings(true)
        .compile("ss_abi_check");
    println!("cargo:rerun-if-changed=c/abi_check.c");
    println!("cargo:rerun-if-changed=include/sharescreen_session.h");
}
