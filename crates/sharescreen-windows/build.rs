fn main() {
    println!("cargo:rerun-if-changed=native/avc_encoder.hpp");
    let version_file = std::path::PathBuf::from(
        std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"),
    )
    .join("../../VERSION");
    let app_version = std::fs::read_to_string(&version_file).unwrap();
    let app_version = app_version.trim();
    assert!(
        app_version.split('.').count() == 3
            && app_version.len() < 32
            && app_version
                .split('.')
                .all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit())),
        "invalid app version"
    );
    println!("cargo:rerun-if-changed={}", version_file.display());
    println!("cargo:rerun-if-env-changed=SHARESCREEN_STABLE");
    let suffix = if std::env::var("SHARESCREEN_STABLE").as_deref() == Ok("1") {
        ""
    } else {
        "-dev"
    };
    let app_version = format!("{app_version}{suffix}");
    println!("cargo:rustc-env=SHARESCREEN_APP_VERSION={app_version}");
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let mut source = String::from("const PAYLOAD:&[(&str,&[u8])]=&[\n");
    if let Some(dir) = std::env::var_os("SHARESCREEN_SETUP_PAYLOAD") {
        let root = std::path::PathBuf::from(dir).canonicalize().unwrap();
        fn collect(
            root: &std::path::Path,
            path: &std::path::Path,
            out: &mut Vec<(String, std::path::PathBuf)>,
        ) {
            for e in std::fs::read_dir(path).unwrap() {
                let e = e.unwrap();
                assert!(
                    !e.file_type().unwrap().is_symlink(),
                    "payload symlink rejected"
                );
                if e.file_type().unwrap().is_dir() {
                    collect(root, &e.path(), out);
                } else {
                    let name = e
                        .path()
                        .strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/");
                    assert!(
                        name == "ShareScreenAgent.exe"
                            || name == "libunwind.dll"
                            || name == "VERSION.txt"
                            || name.ends_with(".md")
                            || name.starts_with("licenses/"),
                        "unexpected payload file"
                    );
                    assert!(
                        !name.ends_with(".pem"),
                        "certificate must not enter installer"
                    );
                    out.push((name, e.path()));
                }
            }
        }
        let mut files = Vec::new();
        collect(&root, &root, &mut files);
        files.sort();
        assert!(
            files.iter().any(|(n, _)| n == "ShareScreenAgent.exe"),
            "missing Agent"
        );
        println!("cargo:rerun-if-changed={}", root.display());
        for (name, path) in files {
            println!("cargo:rerun-if-changed={}", path.display());
            source.push_str(&format!(
                "({name:?},include_bytes!({:?})),\n",
                path.to_string_lossy()
            ));
        }
    }
    source.push_str("];\n");
    std::fs::write(out.join("installer_payload.rs"), source).unwrap();
    println!("cargo:rerun-if-env-changed=SHARESCREEN_SETUP_PAYLOAD");
    println!("cargo:rerun-if-env-changed=SHARESCREEN_LLVM_MINGW_LIB_DIR");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut native = cc::Build::new();
        if std::env::var("TARGET").is_ok_and(|t| t.ends_with("windows-gnullvm")) {
            native.cpp_link_stdlib(None);
            let compiler = native.get_compiler();
            let library = std::env::var_os("SHARESCREEN_LLVM_MINGW_LIB_DIR")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| {
                    compiler
                        .path()
                        .parent()
                        .unwrap()
                        .parent()
                        .unwrap()
                        .join("x86_64-w64-mingw32/lib")
                });
            assert!(
                library.join("libc++.a").is_file(),
                "set SHARESCREEN_LLVM_MINGW_LIB_DIR to the LLVM-MinGW x64 library directory"
            );
            println!("cargo:rustc-link-search=native={}", library.display());

            println!("cargo:rustc-link-lib=static=c++");
            println!("cargo:rustc-link-lib=static=unwind");
        }
        native
            .cpp(true)
            .std("c++17")
            .flag_if_supported("/utf-8")
            .define(
                "SHARESCREEN_APP_VERSION",
                Some(format!("\"{app_version}\"").as_str()),
            )
            .static_crt(true)
            .file("native/controller.cpp")
            .file("native/capture.cpp")
            .file("native/receiver.cpp")
            .file("native/manager.cpp")
            .file("native/image_codec.cpp")
            .flag_if_supported("-fno-exceptions")
            .flag_if_supported("-fno-rtti")
            .compile("sharescreen_receiver");
        embed_icon(&out);
        for lib in [
            "mfplat",
            "mfuuid",
            "ole32",
            "windowscodecs",
            "user32",
            "gdi32",
            "gdiplus",
            "oleacc",
            "oleaut32",
            "d3d11",
            "d2d1",
            "dxgi",
            "wmcodecdspuuid",
            "strmiids",
            "shell32",
            "comdlg32",
            "advapi32",
            "uuid",
        ] {
            println!("cargo:rustc-link-lib={lib}");
        }
    }
    println!("cargo:rerun-if-changed=native/workspace_ui.hpp");
    println!("cargo:rerun-if-changed=native/phosphor_icons.hpp");
    println!("cargo:rerun-if-changed=native/manager_layout.hpp");
    println!("cargo:rerun-if-changed=native/manager_rpc.hpp");
    println!("cargo:rerun-if-changed=native/manager_theme.hpp");
    println!("cargo:rerun-if-changed=native/paste_panel.hpp");
    println!("cargo:rerun-if-changed=native/status_hud.hpp");
    println!("cargo:rerun-if-changed=native/input_options.hpp");
    println!("cargo:rerun-if-changed=native/controller.cpp");
    println!("cargo:rerun-if-changed=native/capture.cpp");
    println!("cargo:rerun-if-changed=native/desktop_capture.hpp");
    println!("cargo:rerun-if-changed=native/share_policy.hpp");
    println!("cargo:rerun-if-changed=native/edge_route.hpp");
    println!("cargo:rerun-if-changed=native/role_switch.hpp");
    println!("cargo:rerun-if-changed=native/receiver.cpp");
    println!("cargo:rerun-if-changed=native/receiver_policy.hpp");
    println!("cargo:rerun-if-changed=native/gpu_presenter.hpp");
    println!("cargo:rerun-if-changed=native/aspect_fit.hpp");
    println!("cargo:rerun-if-changed=native/cursor_overlay.hpp");
    println!("cargo:rerun-if-changed=native/manager.cpp");
    println!("cargo:rerun-if-changed=native/image_codec.cpp");
    println!("cargo:rerun-if-changed=native/covered_window.hpp");
    println!("cargo:rerun-if-changed=native/app.rc");
    println!("cargo:rerun-if-changed=native/app.ico");
}

/// Compiles `native/app.rc` and links it into every binary, so Explorer, the Start menu and
/// the taskbar show the ShareScreen icon. LLVM-MinGW builds use its windres; MSVC builds use
/// the Windows SDK's rc.exe, found through the same search the C++ compiler uses.
fn embed_icon(out: &std::path::Path) {
    let manifest = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let rc = manifest.join("native/app.rc");
    let target = std::env::var("TARGET").unwrap();
    let (object, status) = if target.ends_with("-msvc") {
        let object = out.join("app.res");
        let path = cc::windows_registry::find_tool(&target, "cl.exe")
            .and_then(|tool| {
                tool.get_envs()
                    .find(|(k, _)| k.eq_ignore_ascii_case("PATH"))
                    .map(|(_, v)| v.to_os_string())
            })
            .unwrap_or_default();
        let rc_exe = std::env::split_paths(&path)
            .map(|dir| dir.join("rc.exe"))
            .find(|p| p.is_file())
            .unwrap_or_else(|| "rc.exe".into());
        let status = std::process::Command::new(rc_exe)
            .args(["/nologo", "/fo"])
            .arg(&object)
            .arg(&rc)
            .status();
        (object, status)
    } else {
        let object = out.join("app_res.o");
        let windres = std::env::var_os("SHARESCREEN_WINDRES")
            .unwrap_or_else(|| "x86_64-w64-mingw32-windres".into());
        let status = std::process::Command::new(windres)
            .args(["-O", "coff", "-i"])
            .arg(&rc)
            .arg("-o")
            .arg(&object)
            .status();
        (object, status)
    };
    assert!(
        status.as_ref().is_ok_and(|s| s.success()),
        "resource compiler failed for native/app.rc: {status:?}"
    );
    println!("cargo:rustc-link-arg-bins={}", object.display());
}
