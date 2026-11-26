//! Stateless entry point to the stateful geometry router for native event taps.
use crate::{
    arrange::{ArrangeEdit, ArrangeLayout},
    topology::{CursorMover, LogicPoint, Ppi, Surface, SurfaceKind, Topology},
};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct RouteStep {
    pub id: String,
    pub x: i64,
    pub y: i64,
    pub local_x: i64,
    pub local_y: i64,
}

pub fn route_step(
    layout: &ArrangeLayout,
    from: LogicPoint,
    dx: i64,
    dy: i64,
) -> Result<RouteStep, String> {
    PreparedRouter::new(layout)?.step(from, dx, dy)
}

/// An immutable, validated layout for one control lifetime. Native bindings and
/// security checks remain in the caller; motion does not rebuild topology/JSON.
pub struct PreparedRouter {
    topology: Topology,
}
impl PreparedRouter {
    pub fn new(layout: &ArrangeLayout) -> Result<Self, String> {
        ArrangeEdit::validate_blocks(&layout.blocks).map_err(|e| e.to_string())?;
        let surfaces = layout
            .blocks
            .iter()
            .map(|b| {
                Surface::new(
                    SurfaceKind::Latitude,
                    b.id.clone(),
                    b.rect(),
                    Ppi { scaled: b.ppi },
                )
            })
            .collect();
        Ok(Self {
            topology: Topology::new(surfaces).map_err(|e| e.to_string())?,
        })
    }
    pub fn step(&self, from: LogicPoint, dx: i64, dy: i64) -> Result<RouteStep, String> {
        if dx.unsigned_abs() > 100_000 || dy.unsigned_abs() > 100_000 {
            return Err("input delta outside limit".into());
        }
        let topology = &self.topology;
        let mut cursor = CursorMover::new(topology, from).ok_or("cursor outside topology")?;
        let target = LogicPoint {
            x: from.x.checked_add(dx).ok_or("x overflow")?,
            y: from.y.checked_add(dy).ok_or("y overflow")?,
        };
        let step = cursor.step(topology, target);
        let point = topology.route(step.to).ok_or("unroutable result")?;
        let surface = &topology.surfaces()[point.surface];
        Ok(RouteStep {
            id: surface.display.to_string(),
            x: step.to.x,
            y: step.to.y,
            local_x: point.local.x,
            local_y: point.local.y,
        })
    }
    pub fn index(&self, id: &str) -> Option<usize> {
        self.topology
            .surfaces()
            .iter()
            .position(|s| s.display.as_str() == id)
    }
}
