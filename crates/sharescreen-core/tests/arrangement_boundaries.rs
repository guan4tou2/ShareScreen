use sharescreen_core::arrange::{ArrangeBlock, ArrangeEdit, ArrangeLayout};
use sharescreen_core::Ident;

fn block(id: &str, x: i64) -> ArrangeBlock {
    ArrangeBlock {
        id: Ident::new(id).unwrap(),
        name: id.into(),
        width: 100,
        height: 100,
        x,
        y: 0,
        ppi: 100,
        dell: false,
    }
}
#[test]
fn neighboring_edges_snap_to_contact() {
    let layout = ArrangeLayout {
        blocks: vec![block("mac", 0), block("windows", 100)],
    };
    let mut editor = ArrangeEdit::from_layouts(layout.clone(), layout);
    editor.drag(&Ident::new("windows").unwrap(), 15, 0).unwrap();
    assert_eq!(editor.working().blocks[1].x, 100);
    editor.validate().unwrap();
}
#[test]
fn malformed_geometry_is_rejected_without_panicking() {
    for x in [i64::MIN, i64::MAX] {
        assert!(ArrangeEdit::validate_blocks(&[block("bad", x)]).is_err());
    }
    let mut bad = block("bad", 0);
    bad.width = i64::MIN;
    assert!(ArrangeEdit::validate_blocks(&[bad]).is_err());
    assert!(ArrangeEdit::validate_blocks(&[block("same", 0), block("same", 100)]).is_err());
}
#[test]
fn overflowing_drag_preserves_draft() {
    let layout = ArrangeLayout {
        blocks: vec![block("mac", 0)],
    };
    let mut editor = ArrangeEdit::from_layouts(layout.clone(), layout.clone());
    assert!(editor
        .drag(&Ident::new("mac").unwrap(), i64::MAX, 0)
        .is_err());
    assert_eq!(editor.working(), &layout);
}

#[test]
fn magnetic_preview_repairs_visible_overlap_at_scaled_radius_without_committing_baseline() {
    let layout = ArrangeLayout {
        blocks: vec![block("mac", 0), block("win", 100)],
    };
    let mut editor = ArrangeEdit::from_layouts(layout.clone(), layout.clone());
    assert!(editor
        .magnetic_drag(&Ident::new("win").unwrap(), -40, 0, 60, false)
        .unwrap());
    assert_eq!(editor.working().blocks[1].x, 100);
    assert_eq!(editor.baseline(), &layout);
    editor.validate().unwrap();
}
#[test]
fn dropping_closes_large_gaps_and_preserves_vertical_and_negative_arrangements() {
    let layout = ArrangeLayout {
        blocks: vec![block("mac", 0), block("win", 100)],
    };
    let mut editor = ArrangeEdit::from_layouts(layout.clone(), layout);
    let id = Ident::new("win").unwrap();
    editor.magnetic_drag(&id, 450, -170, 20, false).unwrap();
    assert_eq!(
        (editor.working().blocks[1].x, editor.working().blocks[1].y),
        (550, -170)
    );
    editor.cancel();
    assert!(editor.magnetic_drag(&id, 450, -170, 20, true).unwrap());
    editor.validate().unwrap();
    assert!(editor.working().blocks[1].y < 0);
}
#[test]
fn snapping_avoids_other_displays_and_only_corner_contact_is_rejected() {
    let mut top = block("top", 0);
    top.y = -100;
    let layout = ArrangeLayout {
        blocks: vec![block("mac", 0), block("win", 100), top],
    };
    let mut editor = ArrangeEdit::from_layouts(layout.clone(), layout);
    editor
        .magnetic_drag(&Ident::new("win").unwrap(), -100, -100, 60, true)
        .unwrap();
    editor.validate().unwrap();
    let win = &editor.working().blocks[1];
    assert!(win.x != 0 || win.y != -100);
    let other = block("corner", 100);
    let mut diagonal = block("diagonal", 0);
    diagonal.y = 100;
    assert!(!ArrangeEdit::are_adjacent(&other.rect(), &diagonal.rect()));
}
#[test]
fn moving_the_bridge_keeps_both_sides_connected_instead_of_stranding_a_display() {
    let layout = ArrangeLayout {
        blocks: vec![block("left", 0), block("bridge", 100), block("right", 200)],
    };
    let mut editor = ArrangeEdit::from_layouts(layout.clone(), layout.clone());
    editor
        .magnetic_drag(&Ident::new("bridge").unwrap(), 0, 300, 20, true)
        .unwrap();
    editor.validate().unwrap();
    assert_eq!(editor.working().blocks[0], layout.blocks[0]);
    assert_eq!(editor.working().blocks[2], layout.blocks[2]);
}
#[test]
fn magnetic_drag_rejects_overflow_and_is_deterministic() {
    let layout = ArrangeLayout {
        blocks: vec![block("mac", 0), block("win", 100)],
    };
    let mut editor = ArrangeEdit::from_layouts(layout.clone(), layout.clone());
    assert!(editor
        .magnetic_drag(&Ident::new("win").unwrap(), i64::MAX, 0, 20, true)
        .is_err());
    assert_eq!(editor.working(), &layout);
    let mut second = editor.clone();
    editor
        .magnetic_drag(&Ident::new("win").unwrap(), -100, 0, 20, true)
        .unwrap();
    second
        .magnetic_drag(&Ident::new("win").unwrap(), -100, 0, 20, true)
        .unwrap();
    assert_eq!(editor.working(), second.working());
    editor.validate().unwrap();
}
#[test]
fn magnetic_contact_also_aligns_nearby_top_edges() {
    let layout = ArrangeLayout {
        blocks: vec![block("mac", 0), block("win", 100)],
    };
    let mut editor = ArrangeEdit::from_layouts(layout.clone(), layout);
    editor
        .magnetic_drag(&Ident::new("win").unwrap(), 15, 12, 60, false)
        .unwrap();
    assert_eq!(
        (editor.working().blocks[1].x, editor.working().blocks[1].y),
        (100, 0)
    );
    editor.validate().unwrap();
}

#[test]
fn closing_hidden_side_gap_while_already_attached_to_upper_display() {
    let mut mac = block("mac", 1127);
    mac.width = 1800;
    mac.height = 1125;
    let mut win = block("win", 2939);
    win.width = 1536;
    win.height = 864;
    win.ppi = 125;
    let mut top = block("top", 2038);
    top.y = -1080;
    top.width = 1920;
    top.height = 1080;
    let layout = ArrangeLayout {
        blocks: vec![mac, win, top],
    };
    ArrangeEdit::validate_blocks(&layout.blocks).unwrap();
    let mut editor = ArrangeEdit::from_layouts(layout.clone(), layout.clone());
    editor
        .magnetic_drag(&Ident::new("win").unwrap(), 0, 0, 64, true)
        .unwrap();
    assert_eq!(
        editor.working().blocks[1].x,
        2927,
        "A top contact must not mask the 12-point side gap"
    );
    assert_eq!(editor.working().blocks[1].y, 0);
    assert_eq!(editor.working().blocks[0], layout.blocks[0]);
    assert_eq!(editor.working().blocks[2], layout.blocks[2]);
    editor.validate().unwrap();
    use sharescreen_core::{input_route::route_step, topology::LogicPoint};
    assert_eq!(
        route_step(editor.working(), LogicPoint { x: 2927, y: 400 }, -4, 0)
            .unwrap()
            .id,
        "mac"
    );
    assert_eq!(
        route_step(editor.working(), LogicPoint { x: 2926, y: 400 }, 4, 0)
            .unwrap()
            .id,
        "win"
    );
}

#[test]
fn distant_side_gap_is_not_closed_by_secondary_magnetism() {
    let mut mac = block("mac", 1127);
    mac.width = 1800;
    mac.height = 1125;
    let mut win = block("win", 3300);
    win.width = 1536;
    win.height = 864;
    let mut top = block("top", 2038);
    top.y = -1080;
    top.width = 1920;
    top.height = 1080;
    let layout = ArrangeLayout {
        blocks: vec![mac, win, top],
    };
    let mut editor = ArrangeEdit::from_layouts(layout.clone(), layout);
    editor
        .magnetic_drag(&Ident::new("win").unwrap(), 0, 0, 64, true)
        .unwrap();
    assert_eq!(editor.working().blocks[1].x, 3300);
    editor.validate().unwrap();
}
