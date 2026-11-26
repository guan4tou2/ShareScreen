use sharescreen_core::{
    arrange::{ArrangeBlock, ArrangeLayout},
    input_route::route_step,
    topology::LogicPoint,
    Ident,
};

fn screen(id: &str, x: i64, y: i64) -> ArrangeBlock {
    ArrangeBlock {
        id: Ident::new(id).unwrap(),
        name: id.into(),
        width: 100,
        height: 100,
        x,
        y,
        ppi: 100,
        dell: false,
    }
}
#[test]
fn crossing_native_pointer_routes_out_and_back() {
    let layout = ArrangeLayout {
        blocks: vec![screen("mac", -100, 0), screen("windows", 0, 0)],
    };
    let out = route_step(&layout, LogicPoint { x: -1, y: 50 }, 5, 0).unwrap();
    assert_eq!(out.id, "windows");
    assert_eq!(out.local_x, 4);
    let back = route_step(&layout, LogicPoint { x: out.x, y: out.y }, -10, 0).unwrap();
    assert_eq!(back.id, "mac");
}

#[test]
fn laptop_remains_reachable_between_two_mac_surfaces_on_shared_edges() {
    // Mac main / Windows laptop (125% scale) / Mac virtual receiver on Dell.
    // Ownership changes in Swift; geometry must keep the middle screen reachable.
    let mut mac = screen("mac", 0, 0);
    mac.width = 1800;
    mac.height = 1125;
    let mut laptop = screen("laptop", 1800, 0);
    laptop.width = 1536;
    laptop.height = 864;
    laptop.ppi = 125;
    let mut receiver = screen("receiver", 3336, 0);
    receiver.width = 1920;
    receiver.height = 1080;
    let layout = ArrangeLayout {
        blocks: vec![mac, laptop, receiver],
    };
    let from_main = route_step(&layout, LogicPoint { x: 1799, y: 500 }, 4, 0).unwrap();
    assert_eq!(from_main.id, "laptop");
    assert_eq!(from_main.local_x, 3);
    let from_receiver = route_step(&layout, LogicPoint { x: 3336, y: 500 }, -4, 0).unwrap();
    assert_eq!(from_receiver.id, "laptop");
    assert_eq!(from_receiver.local_x, 1532);
    let to_main = route_step(&layout, LogicPoint { x: 1800, y: 500 }, -4, 0).unwrap();
    assert_eq!(to_main.id, "mac");
    let to_receiver = route_step(&layout, LogicPoint { x: 3335, y: 500 }, 4, 0).unwrap();
    assert_eq!(to_receiver.id, "receiver");
    // The laptop has no neighboring pixels at the bottom of either taller screen.
    assert_eq!(
        route_step(&layout, LogicPoint { x: 1799, y: 1000 }, 4, 0)
            .unwrap()
            .id,
        "mac"
    );
    assert_eq!(
        route_step(&layout, LogicPoint { x: 3336, y: 1000 }, -4, 0)
            .unwrap()
            .id,
        "receiver"
    );
}
#[test]
fn remote_laptop_to_external_and_outer_edge_clamp() {
    let layout = ArrangeLayout {
        blocks: vec![
            screen("mac", 0, 0),
            screen("laptop", 100, 0),
            screen("dell", 100, -100),
        ],
    };
    let up = route_step(&layout, LogicPoint { x: 150, y: 1 }, 0, -10).unwrap();
    assert_eq!(up.id, "dell");
    let outer = route_step(&layout, LogicPoint { x: up.x, y: up.y }, 1000, 0).unwrap();
    assert_eq!(outer.id, "dell");
    assert_eq!(outer.local_x, 99);
}
#[test]
fn invalid_layout_and_delta_cannot_enter_native_route() {
    let layout = ArrangeLayout {
        blocks: vec![screen("mac", 0, 0), screen("remote", 101, 0)],
    };
    assert!(route_step(&layout, LogicPoint { x: 99, y: 20 }, 10, 0).is_err());
    let valid = ArrangeLayout {
        blocks: vec![screen("mac", 0, 0)],
    };
    assert!(route_step(&valid, LogicPoint { x: 20, y: 20 }, i64::MAX, 0).is_err());
}

#[test]
fn eight_generic_screens_route_across_multiple_local_and_remote_surfaces() {
    let layout = ArrangeLayout {
        blocks: (0..8)
            .map(|i| screen(&format!("display-{i}"), i * 100, 0))
            .collect(),
    };
    let mut point = LogicPoint { x: 99, y: 50 };
    for i in 1..8 {
        let step = route_step(&layout, point, 100, 0).unwrap();
        assert_eq!(step.id, format!("display-{i}"));
        point = LogicPoint {
            x: step.x,
            y: step.y,
        };
    }
    let mut too_many = layout;
    too_many.blocks.push(screen("ninth", 800, 0));
    assert!(route_step(&too_many, point, 1, 0).is_err());
}

#[test]
fn prepared_router_matches_stateless_geometry_and_rejects_bad_motion() {
    use sharescreen_core::input_route::PreparedRouter;
    let layout = ArrangeLayout {
        blocks: vec![
            screen("mac", -100, 0),
            screen("win", 0, 0),
            screen("extension", 100, 0),
        ],
    };
    let prepared = PreparedRouter::new(&layout).unwrap();
    for x in [-100, -1, 0, 50, 99, 100, 199] {
        for y in [0, 50, 99] {
            for (dx, dy) in [(-150, 0), (-1, -1), (0, 0), (1, 1), (150, 0), (0, 100)] {
                let from = LogicPoint { x, y };
                let a = route_step(&layout, from, dx, dy).unwrap();
                let b = prepared.step(from, dx, dy).unwrap();
                assert_eq!(
                    (a.id, a.x, a.y, a.local_x, a.local_y),
                    (b.id, b.x, b.y, b.local_x, b.local_y)
                );
            }
        }
    }
    assert!(prepared
        .step(LogicPoint { x: 0, y: 0 }, i64::MIN, 0)
        .is_err());
    assert!(prepared.step(LogicPoint { x: 999, y: 0 }, 0, 0).is_err());
}

#[test]
fn prepared_ffi_bounds_and_lifetime() {
    use sharescreen_core::ffi::{
        ss_input_router_create, ss_input_router_free, ss_input_router_step,
    };
    let layout = std::ffi::CString::new(
        serde_json::to_string(&ArrangeLayout {
            blocks: vec![screen("mac", 0, 0), screen("win", 100, 0)],
        })
        .unwrap(),
    )
    .unwrap();
    let handle = ss_input_router_create(layout.as_ptr());
    assert!(!handle.is_null());
    unsafe {
        let mut output = [-7i64; 7];
        assert_eq!(
            ss_input_router_step(handle, 99, 50, 3, 0, output.as_mut_ptr().add(1), 4),
            0
        );
        assert_eq!(output, [-7; 7]);
        assert_eq!(
            ss_input_router_step(handle, 99, 50, 3, 0, output.as_mut_ptr().add(1), 5),
            1
        );
        assert_eq!(output, [-7, 1, 102, 50, 2, 50, -7]);
        assert_eq!(
            ss_input_router_step(handle, 99, 50, i64::MAX, 0, output.as_mut_ptr(), 5),
            0
        );
        assert_eq!(
            ss_input_router_step(std::ptr::null(), 0, 0, 0, 0, output.as_mut_ptr(), 5),
            0
        );
        ss_input_router_free(handle);
        ss_input_router_free(std::ptr::null_mut());
    }
    assert!(ss_input_router_create(std::ptr::null()).is_null());
    assert!(ss_input_router_create(c"{}".as_ptr()).is_null());
}
