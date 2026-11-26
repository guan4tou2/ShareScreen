//! ShareScreen 模擬 CLI。
//!
//! ⚠️ 所有子命令皆為「模擬」——以行程內 loopback 驅動核心，不接觸真實
//! 網路、輸入注入或虛擬顯示器 API。真實平台 adapter 見 sharescreen-macos
//! 與 sharescreen-windows；README 狀態表中標示。
//!
//! 用法：
//!   sharescreen-sim demo [spec.json]      — 跑完整模式切換 demo
//!   sharescreen-sim topology [spec.json]  — 顯示拓撲與路由結果
//!   sharescreen-sim route <spec> <x> <y>  — 查詢座標映射
//!   sharescreen-sim arrange <json edits>  — 排列編輯驗證（簡易驅動）

use sharescreen_core::arrange::ArrangeEdit;
use sharescreen_core::topology::{DisplayId, DisplaySet, Topology};
use sharescreen_sim::{run_demo, DemoSpec};

fn print_demo_log(spec: &DemoSpec) {
    let log = run_demo(spec);
    for line in &log.lines {
        println!(
            "[{:>7} ms] {:>4} {:>9} {}",
            line.now, line.side, line.token, line.detail
        );
    }
}

fn spec_from_arg(arg: Option<&str>) -> Result<DemoSpec, String> {
    match arg {
        None => Ok(DemoSpec::default()),
        Some(path) => {
            let data =
                std::fs::read_to_string(path).map_err(|e| format!("無法讀取 spec {path}：{e}"))?;
            serde_json::from_str(&data).map_err(|e| format!("spec 解析失敗：{e}"))
        }
    }
}

/// `topology` 子命令：印出 surface 列表與邊。
fn cmd_topology(spec: &DemoSpec) -> Result<(), String> {
    let ds = spec.display_set()?;
    let topo = build_topology(&ds)?;
    println!("SIMULATION ONLY — 純拓撲計算（無 OS 呼叫）");
    println!("surfaces:");
    for (i, s) in topo.surfaces().iter().enumerate() {
        println!(
            "  #{i} {:?} display={} rect=({},{}) {}x{} ppi={}",
            s.kind,
            s.display,
            s.logical.x,
            s.logical.y,
            s.logical.size.width,
            s.logical.size.height,
            s.ppi.scaled
        );
    }
    println!("edges:");
    for (i, a) in topo
        .surfaces()
        .iter()
        .enumerate()
        .flat_map(|(i, _)| topo.edges_from(i).map(move |e| (i, e)))
    {
        println!(
            "  #{i} ->  #{} span y_or_x {}..{}",
            a.towards, a.span.start, a.span.end
        );
    }
    Ok(())
}

fn build_topology(ds: &DisplaySet) -> Result<Topology, String> {
    use sharescreen_core::topology::SurfaceKind;
    let mut surfaces = Vec::new();
    surfaces.push(ds.mac.as_surface(SurfaceKind::MacPanel));
    surfaces.push(ds.latitude.as_surface(SurfaceKind::Latitude));
    if let Some(d) = &ds.dell {
        surfaces.push(d.as_surface(SurfaceKind::Dell));
    }
    Topology::new(surfaces).map_err(|e| e.to_string())
}

/// `route` 子命令。
fn cmd_route(spec: &DemoSpec, x: i64, y: i64) -> Result<(), String> {
    let ds = spec.display_set()?;
    let topo = build_topology(&ds)?;
    let mp = topo
        .route(sharescreen_core::LogicPoint { x, y })
        .ok_or("座標不在任何 surface")?;
    let s = &topo.surfaces()[mp.surface];
    println!("SIMULATION ONLY");
    println!(
        "route ({x},{y}) -> surface #{}, {}, local=({},{}) pixel=({},{})",
        mp.surface, s.display, mp.local.x, mp.local.y, mp.pixel.x, mp.pixel.y
    );
    Ok(())
}

/// `arrange` 子命令：依 spec 與 moving 編輯驗證（供 UI 開發對照）。
fn cmd_arrange(spec: &DemoSpec, id: &str, dx: i64, dy: i64) -> Result<(), String> {
    let ds = spec.display_set()?;
    let mut ed = ArrangeEdit::new(&ds);
    let did = DisplayId::new(id).map_err(|e| e.to_string())?;
    ed.drag(&did, dx, dy).map_err(|e| e.to_string())?;
    match ed.validate() {
        Ok(()) => println!("SIMULATION ONLY — 吸附後有效： {:?}", ed.working_layout()),
        Err(e) => println!("SIMULATION ONLY — 拒絕套用：{e}"),
    }
    Ok(())
}

fn usage() -> ! {
    eprintln!(
        "用法：\n  sharescreen-sim demo [spec.json]\n  sharescreen-sim topology [spec.json]\n  sharescreen-sim route [spec.json] <x> <y>\n  sharescreen-sim arrange [spec.json] <id> <dx> <dy>\n\n⚠️ 全部皆為 loopback 模擬，無真實網路／OS 互動。"
    );
    std::process::exit(2);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else { usage() };
    let rest: Vec<&str> = args[1..].iter().map(|s| s.as_str()).collect();
    let maybe_spec_path = rest.first().filter(|a| a.ends_with(".json")).copied();
    match (cmd.as_str(), maybe_spec_path, rest) {
        ("demo", spec, _) => match spec_from_arg(spec) {
            Ok(s) => {
                print_demo_log(&s);
            }
            Err(e) => eprintln!("{e}"),
        },
        ("topology", spec, _) => match spec_from_arg(spec).and_then(|s| cmd_topology(&s)) {
            Ok(()) => {}
            Err(e) => eprintln!("{e}"),
        },
        ("route", spec, rest) => {
            let positional: Vec<&str> = rest
                .iter()
                .filter(|a| !a.ends_with(".json"))
                .copied()
                .collect();
            if positional.len() != 2 {
                usage();
            }
            let x = positional[0].parse::<i64>().unwrap_or_else(|_| usage());
            let y = positional[1].parse::<i64>().unwrap_or_else(|_| usage());
            let spec = match spec_from_arg(spec) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            };
            if let Err(e) = cmd_route(&spec, x, y) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        ("arrange", spec, rest) => {
            let positional: Vec<&str> = rest
                .iter()
                .filter(|a| !a.ends_with(".json"))
                .copied()
                .collect();
            if positional.len() != 3 {
                usage();
            }
            let dx = positional[1].parse::<i64>().unwrap_or_else(|_| usage());
            let dy = positional[2].parse::<i64>().unwrap_or_else(|_| usage());
            let spec = match spec_from_arg(spec) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            };
            if let Err(e) = cmd_arrange(&spec, positional[0], dx, dy) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        _ => usage(),
    }
}
