//! The C headers are the only declaration Swift sees. This test keeps them
//! identical to the Rust exports: same names, same parameter and return types.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Rust source files that export C symbols, found by scanning every crate.
pub fn exporting_sources() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root().join("crates")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            if path.is_dir() {
                if !["target", "tests", "native", "include"].contains(&name.as_str()) {
                    stack.push(path);
                }
            } else if name.ends_with(".rs")
                && std::fs::read_to_string(&path)
                    .unwrap()
                    .contains("#[no_mangle]")
            {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

fn rust_type(raw: &str) -> String {
    let t: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let (prefix, base) = if let Some(rest) = t.strip_prefix("*const ") {
        ("*const ", rest)
    } else if let Some(rest) = t.strip_prefix("*mut ") {
        ("*mut ", rest)
    } else {
        ("", t.as_str())
    };
    let base = base.rsplit("::").next().unwrap().trim();
    match (prefix, base) {
        ("*const ", "c_char") => "cstr",
        ("*mut ", "c_char") => "str",
        ("*mut ", "SessionInner") => "handle",
        ("*const ", "c_void") => "cptr",
        ("*mut ", "c_void" | "CursorSender" | "VideoSender" | "PairingClient") => "ptr",
        ("*const ", "u8") => "cu8p",
        ("*mut ", "u8") => "u8p",
        ("*mut ", "i32") => "i32p",
        ("*mut ", "i64") => "i64p",
        ("", "i32") => "i32",
        ("", "u32") => "u32",
        ("", "i64") => "i64",
        ("", "u64") => "u64",
        ("", "usize") => "usize",
        ("", "bool") => "bool",
        ("", "") => "void",
        other => panic!("unmapped Rust FFI type {other:?} in {raw:?}"),
    }
    .into()
}

fn c_type(raw: &str) -> String {
    // Drop the parameter name: the last identifier unless the whole thing is a type.
    let spaced = raw.replace('*', " * ");
    let mut tokens: Vec<&str> = spaced.split_whitespace().collect();
    let type_words = [
        "const",
        "char",
        "void",
        "int",
        "unsigned",
        "int32_t",
        "uint32_t",
        "int64_t",
        "uint64_t",
        "size_t",
        "uint8_t",
        "bool",
        "ss_session_handle_t",
        "*",
    ];
    if tokens.len() > 1 && !type_words.contains(tokens.last().unwrap()) {
        tokens.pop();
    }
    let t = tokens.join(" ");
    match t.as_str() {
        "const char *" | "char const *" => "cstr",
        "char *" => "str",
        "ss_session_handle_t *" => "handle",
        "const void *" => "cptr",
        "void *" => "ptr",
        "const uint8_t *" => "cu8p",
        "uint8_t *" => "u8p",
        "int32_t *" => "i32p",
        "int64_t *" => "i64p",
        "int" | "int32_t" => "i32",
        "unsigned" | "unsigned int" | "uint32_t" => "u32",
        "int64_t" => "i64",
        "uint64_t" => "u64",
        "size_t" => "usize",
        "bool" => "bool",
        "void" | "" => "void",
        other => panic!("unmapped C type {other:?} in {raw:?}"),
    }
    .into()
}

type Signature = (Vec<String>, String);

fn rust_exports() -> BTreeMap<String, Signature> {
    let mut out = BTreeMap::new();
    for file in exporting_sources() {
        let source = std::fs::read_to_string(&file).unwrap();
        let lines: Vec<&str> = source.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            if i == 0 || lines[i - 1].trim() != "#[no_mangle]" {
                continue;
            }
            let Some(after) = line.split("extern \"C\" fn ").nth(1) else {
                continue;
            };
            let mut text = after.to_string();
            let mut j = i;
            while !text.contains('{') {
                j += 1;
                text.push(' ');
                text.push_str(lines[j].trim());
            }
            let name = text.split('(').next().unwrap().trim().to_string();
            let open = text.find('(').unwrap();
            let close = text.rfind(')').unwrap();
            let params = text[open + 1..close]
                .split(',')
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(|p| rust_type(p.split_once(':').unwrap().1))
                .collect();
            let tail = &text[close + 1..text.find('{').unwrap()];
            let ret = rust_type(tail.trim().trim_start_matches("->").trim());
            assert!(
                out.insert(name.clone(), (params, ret)).is_none(),
                "{name} exported twice"
            );
        }
    }
    out
}

fn header_prototypes() -> BTreeMap<String, Signature> {
    let headers = [
        "crates/sharescreen-core/include/sharescreen_core.h",
        "crates/sharescreen-macos/include/sharescreen_macos.h",
        "crates/sharescreen-session/include/sharescreen_session.h",
    ];
    let mut out = BTreeMap::new();
    for header in headers {
        let raw = std::fs::read_to_string(root().join(header)).unwrap();
        // Strip comments and preprocessor lines, then split statements on ';'.
        let mut code = String::new();
        let mut rest = raw.as_str();
        while let Some(start) = rest.find("/*") {
            code.push_str(&rest[..start]);
            rest = &rest[rest[start..].find("*/").unwrap() + start + 2..];
        }
        code.push_str(rest);
        let code: String = code
            .lines()
            .map(|l| l.split("//").next().unwrap())
            .filter(|l| !l.trim_start().starts_with('#'))
            .collect::<Vec<_>>()
            .join(" ");
        for statement in code.split(';') {
            let s = statement.replace("extern \"C\" {", " ").replace('}', " ");
            let s = s.trim();
            if s.is_empty() || s.starts_with("typedef") || !s.contains('(') {
                continue;
            }
            let open = s.find('(').unwrap();
            let head = s[..open].replace('*', " * ");
            let mut words: Vec<&str> = head.split_whitespace().collect();
            let name = words.pop().unwrap().to_string();
            let ret = c_type(&words.join(" "));
            let inner = &s[open + 1..s.rfind(')').unwrap()];
            let params: Vec<String> = if inner.trim() == "void" {
                Vec::new()
            } else {
                inner
                    .split(',')
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
                    .map(c_type)
                    .collect()
            };
            assert!(
                out.insert(name.clone(), (params, ret)).is_none(),
                "{name} declared twice in headers"
            );
        }
    }
    out
}

#[test]
fn headers_match_every_rust_export() {
    let rust = rust_exports();
    let c = header_prototypes();
    assert!(rust.len() >= 55, "only {} exports found", rust.len());
    let mut problems = Vec::new();
    for (name, signature) in &rust {
        match c.get(name) {
            None => problems.push(format!("{name}: exported but missing from the headers")),
            Some(declared) if declared != signature => problems.push(format!(
                "{name}: Rust {:?} -> {} but header {:?} -> {}",
                signature.0, signature.1, declared.0, declared.1
            )),
            Some(_) => {}
        }
    }
    for name in c.keys() {
        if !rust.contains_key(name) {
            problems.push(format!("{name}: declared in a header but not exported"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
