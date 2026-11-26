//! 拓撲模型與幾何路由。
//!
//! 以「邏輯單位」（point）描述畫面位置；負座標與混合 DPI 皆合法，
//! 但矩形不得重疊、不得有非法尺寸。路由將 [`LogicPoint`] 映射到所屬
//! [`Surface`]，跨 surface 邊界僅在具共享區間的相鄰矩形之間有效。

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::types::Ident;

/// 裝置角色集合：Mac、Latitude、Dell 的幾何一次供給。
///
/// 這比 Vec<Display（順序）更明確，避免「第一個就是 Mac」之類隱含規則。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplaySet {
    /// Mac 內建面板。
    pub mac: Display,
    /// Latitude 的 Windows 畫面。
    pub latitude: Display,
    /// Dell 顯示器；可能因拔除而為 None（此時僅在 Windows mode 可用，
    /// Mac mode 將無 Dell 不能 enable）。
    pub dell: Option<Display>,
}

impl DisplaySet {
    /// 全部實體顯示器列表（不含 Dell 缺席欄位）。
    pub fn all(&self) -> Vec<Display> {
        let mut v = vec![self.mac.clone(), self.latitude.clone()];
        if let Some(d) = &self.dell {
            v.push(d.clone());
        }
        v
    }
}

/// 顯示器 ID：由平台端提供之穩定字串（例如 EDID UUID 或 Win32 device path hash）。
pub type DisplayId = Ident;

/// 邏輯尺寸（point，可為任意 i32 座標系）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LogicalSize {
    /// 寬（> 0）。
    pub width: i64,
    /// 高（> 0）。
    pub height: i64,
}

/// 邏輯矩形：左上角位置 + 尺寸。位置可為負。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LogicalRect {
    /// 左上 x。
    pub x: i64,
    /// 左上 y。
    pub y: i64,
    /// 尺寸。
    pub size: LogicalSize,
}

impl LogicalRect {
    /// 座標與尺寸的安全上限（sqrt(i64::MAX) 級別，供幾何預檢）。
    pub const MAX_COORD: i64 = 1 << 30;

    /// 左緣（含）。
    pub const fn left(&self) -> i64 {
        self.x
    }

    /// 上緣（含）。
    pub const fn top(&self) -> i64 {
        self.y
    }

    /// 右緣（不含）。
    pub const fn right(&self) -> i64 {
        self.x + self.size.width
    }

    /// 下緣（不含）。
    pub const fn bottom(&self) -> i64 {
        self.y + self.size.height
    }

    /// 與其它矩形的重疊區域；無重疊回 None。
    pub fn intersection(&self, other: &LogicalRect) -> Option<LogicalRect> {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = self.right().min(other.right());
        let y1 = self.bottom().min(other.bottom());
        if x1 > x0 && y1 > y0 {
            Some(LogicalRect {
                x: x0,
                y: y0,
                size: LogicalSize {
                    width: x1 - x0,
                    height: y1 - y0,
                },
            })
        } else {
            None
        }
    }

    /// 內含判斷（含邊界）。
    pub const fn contains(&self, x: i64, y: i64) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    /// 檢查尺寸合法（> 0）。
    pub const fn is_valid(&self) -> bool {
        self.size.width > 0 && self.size.height > 0
    }

    /// 幾何安全檢查：座標與尺寸須在安全界內，且 x+width、y+height
    /// 可以 checked 加法不溢出（供 right()/bottom() 與像素換算使用）。
    pub const fn is_safe(&self) -> bool {
        const MAX: i64 = LogicalRect::MAX_COORD;
        let in_range = self.x >= -MAX
            && self.x <= MAX
            && self.y >= -MAX
            && self.y <= MAX
            && self.size.width > 0
            && self.size.width <= MAX
            && self.size.height > 0
            && self.size.height <= MAX;
        if !in_range {
            return false;
        }
        // checked add via saturating 非法；const 判斷：
        let xr = self.x + self.size.width; // in-range 下不可能溢位
        let yb = self.y + self.size.height;
        xr <= MAX && xr >= -MAX && yb <= MAX && yb >= -MAX
    }
}

/// 邏輯座標點。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LogicPoint {
    /// x（可為負）。
    pub x: i64,
    /// y（可為負）。
    pub y: i64,
}

/// 實體像素座標點（相對 surface 原點）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PixelPoint {
    /// x。
    pub x: i64,
    /// y。
    pub y: i64,
}

/// 映射結果：落在哪個 surface、局部邏輯座標與像素座標。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MappedPoint {
    /// 命中的 surface。
    pub surface: SurfaceId,
    /// surface 局部邏輯座標。
    pub local: LogicPoint,
    /// surface 局部實體像素座標（logical × scale）。
    pub pixel: PixelPoint,
}

/// 實體顯示器幾何單位別名（保留給未來實體座標需求）。
pub type Inches = f32;

/// 邏輯 PPI／縮放比（以 100 為 1.0×，例如 200 = 2x）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Ppi {
    /// 縮放倍率 ×100。
    pub scaled: u32,
}

impl Ppi {
    /// 經縮放比的允許值域（50..=400，即 0.5×–4×）。
    pub const MIN_SCALED: u32 = 50;
    pub const MAX_SCALED: u32 = 400;

    /// 1.0×
    pub const ONE: Ppi = Ppi { scaled: 100 };
    /// 2.0×（Mac 預設 HiDPI）
    pub const TWO: Ppi = Ppi { scaled: 200 };

    /// 驗證縮放比在允許範圍（拒絕 0、負值無意義、過大）。
    pub const fn is_valid(self) -> bool {
        self.scaled >= Self::MIN_SCALED && self.scaled <= Self::MAX_SCALED
    }
}

/// 實體顯示器描述：穩定 ID、幾何、DPI 與平台名稱。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Display {
    /// 穩定顯示器 ID。
    pub id: DisplayId,
    /// 使用者可讀名稱。
    pub name: String,
    /// 邏輯矩形（全域座標）。
    pub logical: LogicalRect,
    /// 縮放比。
    pub ppi: Ppi,
}

impl Display {
    /// 轉為可路由的 Surface（kind 依模式決定）。
    pub fn as_surface(&self, kind: SurfaceKind) -> Surface {
        Surface {
            kind,
            display: self.id.clone(),
            logical: self.logical,
            ppi: self.ppi,
        }
    }
}

/// Surface 的角色。Windows mode 下 Dell 取代 Latitude 成為 primary 之外的
/// 遠端目標；Mac mode 下 Dell 由 receiver window 表達、Latitude surface 不變。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SurfaceKind {
    /// Mac 內建面板。
    MacPanel,
    /// Latitude 的 Windows 桌面畫面。
    Latitude,
    /// Dell 顯示器：Windows mode 為 Windows 桌面延伸；Mac mode 為 receiver 視窗。
    Dell,
}

/// 可路由表面：實體顯示器的當前角色。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Surface {
    /// 角色標籤。
    pub kind: SurfaceKind,
    /// 對應實體顯示器。
    pub display: DisplayId,
    /// 全域邏輯矩形。
    pub logical: LogicalRect,
    /// 縮放比。
    pub ppi: Ppi,
}

impl Surface {
    /// 建構簡便函式。
    pub const fn new(
        kind: SurfaceKind,
        display: DisplayId,
        logical: LogicalRect,
        ppi: Ppi,
    ) -> Self {
        Surface {
            kind,
            display,
            logical,
            ppi,
        }
    }
}

/// 拓撲：surface 集合與共享邊。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Topology {
    surfaces: Vec<Surface>,
    edges: HashMap<(SurfaceId, SurfaceId), Edge>,
}

/// Surface 的識別序號（拓撲內唯一）。
pub type SurfaceId = usize;

/// 兩相鄰 surface 間的共享区间描述。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edge {
    /// 另一側 surface。
    pub towards: SurfaceId,
    /// 共享邏輯區段（沿共享邊的一維區間，以全域座標表示）。
    pub span: Span,
}

/// 一維區間（start 含、end 不含）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    /// 起。
    pub start: i64,
    /// 迄（不含）。
    pub end: i64,
}

impl Span {
    /// 是否包含點。
    pub const fn contains(&self, v: i64) -> bool {
        v >= self.start && v < self.end
    }

    /// 區段長度。
    pub const fn len(&self) -> i64 {
        self.end - self.start
    }

    /// 是否為空。
    pub const fn is_empty(&self) -> bool {
        self.len() <= 0
    }
}

/// 拓撲驗證與路由錯誤。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TopologyError {
    /// 集合為空。
    #[error("拓撲不可為空：至少需要一個 surface")]
    Empty,
    /// 超過數量上限。
    #[error("拓撲 surface 數超過上限 {0}")]
    TooManySurfaces(usize),
    /// 無效尺寸。
    #[error("surface {0:?} 尺寸非法（寬高必須 > 0）")]
    InvalidSize(SurfaceId),
    /// 矩形重疊。
    #[error("surface {0:?} 與 {1:?} 邏輯重疊")]
    Overlap(SurfaceId, SurfaceId),
    /// 同名重複。
    #[error("同一顯示器 {0} 被重複加入")]
    DuplicateDisplay(crate::types::Ident),
    /// 邊數超過上限。
    #[error("邊數超過上限")]
    TooManyEdges,
    /// 內部錯誤（防呆；不應發生）。
    #[error("內部錯誤")]
    Internal,
    /// 幾何超出安全界（可能導致加法溢位）。
    #[error("surface {0} 幾何數值超出安全界（拒絕極端座標／尺寸）")]
    UnsafeGeometry(SurfaceId),
    /// ppi 超出允許範圍。
    #[error("surface {0} 縮放比超出允許範圍（50..=400）")]
    InvalidPpi(SurfaceId),
}

/// surface 數量上限（含虛擬）。
pub const MAX_SURFACES: usize = 8;

impl Topology {
    /// 從 surface 列表建構，進行完整驗證（尺寸、重疊、重複、數量）。
    ///
    /// 邊在構建後由 [`Topology::rebuild_edges`] 推導：任何兩矩形只要共享
    /// 至少 1px 長度的邊界接觸（垂直或水平相鄰、可部分重疊 span）就成鄰。
    pub fn new(surfaces: Vec<Surface>) -> Result<Self, TopologyError> {
        if surfaces.is_empty() {
            return Err(TopologyError::Empty);
        }
        if surfaces.len() > MAX_SURFACES {
            return Err(TopologyError::TooManySurfaces(MAX_SURFACES));
        }
        let mut seen: HashMap<&DisplayId, SurfaceId> = HashMap::new();
        for (i, s) in surfaces.iter().enumerate() {
            if !s.logical.is_valid() {
                return Err(TopologyError::InvalidSize(i));
            }
            if !s.logical.is_safe() {
                return Err(TopologyError::UnsafeGeometry(i));
            }
            if !s.ppi.is_valid() {
                return Err(TopologyError::InvalidPpi(i));
            }
            if seen.insert(&s.display, i).is_some() {
                return Err(TopologyError::DuplicateDisplay(s.display.clone()));
            }
        }
        // 重疊檢查：O(n²) 但 n ≤ 8。
        for i in 0..surfaces.len() {
            for j in (i + 1)..surfaces.len() {
                if surfaces[i]
                    .logical
                    .intersection(&surfaces[j].logical)
                    .is_some()
                {
                    return Err(TopologyError::Overlap(i, j));
                }
            }
        }
        let mut topo = Topology {
            surfaces,
            edges: HashMap::new(),
        };
        topo.rebuild_edges()?;
        Ok(topo)
    }

    /// 由 display 列表建構（kind 依序標示）。
    pub fn from_displays(
        displays: &[Display],
        kinds: &[SurfaceKind],
    ) -> Result<Self, TopologyError> {
        let surfaces = displays
            .iter()
            .zip(kinds.iter())
            .map(|(d, k)| d.as_surface(*k))
            .collect::<Vec<_>>();
        Topology::new(surfaces)
    }

    /// 依目前矩形重算相鄰關係。相鄰判定：兩矩形共享一條 ≥ 1 的邊界接觸。
    ///
    /// 垂直相鄰：一方的 right == 另方的 left，且 y 區間重疊 ≥ 1。
    /// 水平相鄰：一方的 bottom == 另方的 top，且 x 區間重疊 ≥ 1。
    pub fn rebuild_edges(&mut self) -> Result<(), TopologyError> {
        self.edges.clear();
        for i in 0..self.surfaces.len() {
            for j in (i + 1)..self.surfaces.len() {
                let (a, b) = (&self.surfaces[i], &self.surfaces[j]);
                let a_r = &a.logical;
                let b_r = &b.logical;
                let span: Option<(i64, i64)> =
                    if a_r.right() == b_r.left() || b_r.right() == a_r.left() {
                        let y0 = a_r.y.max(b_r.y);
                        let y1 = a_r.bottom().min(b_r.bottom());
                        (y1 > y0).then_some((y0, y1))
                    } else if a_r.bottom() == b_r.top() || b_r.bottom() == a_r.top() {
                        let x0 = a_r.x.max(b_r.x);
                        let x1 = a_r.right().min(b_r.right());
                        (x1 > x0).then_some((x0, x1))
                    } else {
                        None
                    };
                if let Some((s0, s1)) = span {
                    let span = Span { start: s0, end: s1 };
                    let e_i = Edge { towards: j, span };
                    let e_j = Edge { towards: i, span };
                    if self.edges.len() >= 2 * MAX_SURFACES * MAX_SURFACES {
                        return Err(TopologyError::TooManyEdges);
                    }
                    self.edges.insert((i, j), e_i);
                    self.edges.insert((j, i), e_j);
                }
            }
        }
        Ok(())
    }

    /// 共享邊查詢。
    pub fn edge(&self, from: SurfaceId, to: SurfaceId) -> Option<&Edge> {
        self.edges.get(&(from, to))
    }

    /// 指定 surface 的所有邊。
    pub fn edges_from(&self, from: SurfaceId) -> impl Iterator<Item = &Edge> {
        self.edges
            .keys()
            .filter(move |k| k.0 == from)
            .filter_map(move |k| self.edges.get(k))
    }

    /// surfaces 存取。
    pub fn surfaces(&self) -> &[Surface] {
        &self.surfaces
    }

    /// 內部僅供 CursorMover 使用之 surface 存取。
    pub(crate) fn surface(&self, id: SurfaceId) -> Option<&Surface> {
        self.surfaces.get(id)
    }

    /// 找到 kind 對應之 surface。
    pub fn find_kind(&self, kind: SurfaceKind) -> Option<SurfaceId> {
        self.surfaces.iter().position(|s| s.kind == kind)
    }

    /// 將全域邏輯點映射至所屬 surface；落點在邊界（含）時歸屬左上者，
    /// 其餘落在集合外面者回 None。
    pub fn route(&self, p: LogicPoint) -> Option<MappedPoint> {
        // 邊界包含規則：x ∈ [x, right) ∧ y ∈ [y, bottom)。對落在
        // 兩矩形交界線（上一個的 bottom == 下一個的 top）的座標採
        // 后者優先，與 macOS／Windows 對「滑鼠在邊界上」的行為一致。
        for (id, s) in self.surfaces.iter().enumerate() {
            if s.logical.contains(p.x, p.y) {
                let local = LogicPoint {
                    x: p.x - s.logical.x,
                    y: p.y - s.logical.y,
                };
                // 像素 = 邏輯 × scale / 100；surface 局部座標必在
                // [0, width) 內且 width 已受 MAX_COORD 限制，i64 乘法
                // 不可能溢位（scale ≤ 400 → 乘積 ≤ 2^30 × 400 ≪ i64::MAX）。
                let scale = s.ppi.scaled as i64;
                return Some(MappedPoint {
                    surface: id,
                    local,
                    pixel: PixelPoint {
                        x: local.x * scale / 100,
                        y: local.y * scale / 100,
                    },
                });
            }
        }
        None
    }

    /// 在指定 surface 的 `side` 邊上找 exit 座標覆蓋之相鄰 surface。
    /// `exit_pt` 的垂直座標（side 為 Left/Right 時取 y，Top/Bottom 取 x）
    /// 必須落在共享 span 內。
    pub fn neighbors_at(
        &self,
        from: SurfaceId,
        side: Side,
        exit_pt: LogicPoint,
    ) -> Option<SurfaceId> {
        let span_val = if side.horizontal() {
            exit_pt.y
        } else {
            exit_pt.x
        };
        let a = &self.surfaces[from].logical;
        let touching = |b: &LogicalRect| match side {
            Side::Right => a.right() == b.left(),
            Side::Left => a.left() == b.right(),
            Side::Bottom => a.bottom() == b.top(),
            Side::Top => a.top() == b.bottom(),
        };
        for e in self.edges_from(from) {
            let b = &self.surfaces[e.towards].logical;
            if touching(b) && e.span.contains(span_val) {
                return Some(e.towards);
            }
        }
        None
    }

    /// 給定找到之 surface id 與局部座標，換算全域座標（回送用）。
    pub fn to_global(&self, surface: SurfaceId, local: LogicPoint) -> Option<LogicPoint> {
        self.surfaces.get(surface).map(|s| LogicPoint {
            x: local.x + s.logical.x,
            y: local.y + s.logical.y,
        })
    }
}

/// 視窗定位（Mac 模式 receiver 佈局用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowPlacement {
    /// 全域邏輯 x。
    pub x: i64,
    /// 全域邏輯 y。
    pub y: i64,
    /// 寬。
    pub width: i64,
    /// 高。
    pub height: i64,
}

/// 游標移動方向之 surface 邊（離開側）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// 右。
    Right,
    /// 左。
    Left,
    /// 下。
    Bottom,
    /// 上。
    Top,
}

impl Side {
    /// 對側（進入另一 surface 時對應的邊）。
    pub const fn opposite(self) -> Side {
        match self {
            Side::Right => Side::Left,
            Side::Left => Side::Right,
            Side::Bottom => Side::Top,
            Side::Top => Side::Bottom,
        }
    }

    /// 是水平（Left/Right）邊。
    pub const fn horizontal(self) -> bool {
        matches!(self, Side::Left | Side::Right)
    }
}

/// 游標移動狀態機（stateful crossing）：禁止跳過空隙或非相鄰螢幕。
///
/// - 目標在同一 surface → 直接移動。
/// - 跨界：沿直線找離開邊；該邊必須有共享 span 覆蓋 exit 座標之相鄰
///   surface 才可通過，否則 clamp 至邊界前一點。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorMover {
    /// 目前所在 surface。
    pub on: SurfaceId,
    /// 目前全域邏輯位置。
    pub at: LogicPoint,
    hops: usize,
}

/// 一次移動的結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    /// 實際可到達之位置。
    pub to: LogicPoint,
    /// 目的地 surface（None 表示仍停在原處邊界）。
    pub surface: Option<SurfaceId>,
    /// 說明 token：moved / blocked / clamped。
    pub how: &'static str,
}

impl CursorMover {
    /// 從指定位置初始化；位置必須已落在拓撲內。
    pub fn new(topo: &Topology, at: LogicPoint) -> Option<Self> {
        let mp = topo.route(at)?;
        Some(CursorMover {
            on: mp.surface,
            at,
            hops: 0,
        })
    }

    /// 由已知狀態重建（跨 reducer 事件使用）。
    pub const fn resume(on: SurfaceId, at: LogicPoint) -> Self {
        CursorMover { on, at, hops: 0 }
    }

    /// 嘗試移動到指定點；不允許跳過空隙或非相鄰螢幕。
    pub fn step(&mut self, topo: &Topology, target: LogicPoint) -> Step {
        const MAX_HOPS: usize = MAX_SURFACES;
        if topo.surfaces[self.on].logical.contains(target.x, target.y) {
            self.at = target;
            self.hops = 0;
            return Step {
                to: target,
                surface: Some(self.on),
                how: "moved",
            };
        }
        let mut cur = self.at;
        let mut on = self.on;
        let mut hops = 0;
        loop {
            let rect = topo.surfaces[on].logical;
            let Some((side, exit_pt)) = exit_point(&rect, cur, target) else {
                self.at = cur;
                self.hops = 0;
                return Step {
                    to: cur,
                    surface: Some(on),
                    how: "clamped",
                };
            };
            // 入口點（沿直線的下一 surface）
            let neighbor = topo.neighbors_at(on, side, exit_pt);
            let stop = clamp_before(&rect, side, cur, target);
            match neighbor {
                Some(next) => {
                    let nxt = &topo.surfaces[next].logical;
                    let entry = enter_point(nxt, side, exit_pt);
                    if entry == cur {
                        // 無位移（極小步）：blocked
                        self.at = cur;
                        self.hops = hops;
                        return Step {
                            to: cur,
                            surface: Some(on),
                            how: "blocked",
                        };
                    }
                    hops += 1;
                    if hops > MAX_HOPS {
                        self.at = stop;
                        self.on = on;
                        self.hops = hops;
                        return Step {
                            to: stop,
                            surface: Some(on),
                            how: "clamped",
                        };
                    }
                    cur = entry;
                    on = next;
                    if nxt.contains(target.x, target.y) {
                        self.at = target;
                        self.on = on;
                        self.hops = 0;
                        return Step {
                            to: target,
                            surface: Some(on),
                            how: "moved",
                        };
                    }
                    continue;
                }
                None => {
                    self.at = stop;
                    self.on = on;
                    self.hops = hops;
                    let how = if stop == cur { "blocked" } else { "clamped" };
                    return Step {
                        to: stop,
                        surface: Some(on),
                        how,
                    };
                }
            }
        }
    }
}

/// 直線 from→to 在 rect 內的第一個離開邊（from 須在 rect 內）。
fn exit_point(rect: &LogicalRect, from: LogicPoint, to: LogicPoint) -> Option<(Side, LogicPoint)> {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let mut best: Option<(Side, LogicPoint)> = None;
    let mut best_t = f64::MAX;
    let consider = |side: Side,
                    t: f64,
                    pt: LogicPoint,
                    best: &mut Option<(Side, LogicPoint)>,
                    bt: &mut f64| {
        if t >= 0.0 && t < *bt {
            *bt = t;
            *best = Some((side, pt));
        }
    };
    if dx > 0 {
        let t = (rect.right() - from.x) as f64 / dx as f64;
        let y = from.y as f64 + dy as f64 * t;
        let pt = LogicPoint {
            x: rect.right(),
            y: y.floor() as i64,
        };
        consider(Side::Right, t, pt, &mut best, &mut best_t);
    } else if dx < 0 {
        let t = (rect.left() - from.x) as f64 / dx as f64;
        let y = from.y as f64 + dy as f64 * t;
        let pt = LogicPoint {
            x: rect.left(),
            y: y.floor() as i64,
        };
        consider(Side::Left, t, pt, &mut best, &mut best_t);
    }
    if dy > 0 {
        let t = (rect.bottom() - from.y) as f64 / dy as f64;
        let x = from.x as f64 + dx as f64 * t;
        let pt = LogicPoint {
            x: x.floor() as i64,
            y: rect.bottom(),
        };
        consider(Side::Bottom, t, pt, &mut best, &mut best_t);
    } else if dy < 0 {
        let t = (rect.top() - from.y) as f64 / dy as f64;
        let x = from.x as f64 + dx as f64 * t;
        let pt = LogicPoint {
            x: x.floor() as i64,
            y: rect.top(),
        };
        consider(Side::Top, t, pt, &mut best, &mut best_t);
    }
    best
}

/// 停在 rect 內語義下最後一個可到達點（沿 from→to 方向、不跨出邊界）。
fn clamp_before(rect: &LogicalRect, side: Side, from: LogicPoint, to: LogicPoint) -> LogicPoint {
    // 沿線段求 rect∩[from,to) 相交的最末點：以 exit_point 的前一點
    let Some((_, e)) = exit_point(rect, from, to) else {
        return from;
    };
    // 沿邊界那一軸退 1 單位，修正另一軸座標至 rect 界內
    let y_in = e.y.clamp(rect.top(), rect.bottom().saturating_sub(1));
    let x_in = e.x.clamp(rect.left(), rect.right().saturating_sub(1));
    match side {
        Side::Right => LogicPoint {
            x: rect.right().saturating_sub(1),
            y: y_in.min(to.y.max(from.y)),
        },
        Side::Left => LogicPoint {
            x: rect.left(),
            y: y_in,
        },
        Side::Bottom => LogicPoint {
            x: x_in,
            y: rect.bottom().saturating_sub(1).min(to.y.max(from.y)),
        },
        Side::Top => LogicPoint {
            x: x_in,
            y: rect.top(),
        },
    }
}

/// 進入另一 surface 的入口（對側邊；並把 riding 座標 clamp 至該 surface 界內）。
fn enter_point(next: &LogicalRect, from_side: Side, exit_pt: LogicPoint) -> LogicPoint {
    let side = from_side.opposite();
    match side {
        Side::Right => LogicPoint {
            x: next.right().saturating_sub(1),
            y: exit_pt.y.clamp(next.top(), next.bottom().saturating_sub(1)),
        },
        Side::Left => LogicPoint {
            x: next.left(),
            y: exit_pt.y.clamp(next.top(), next.bottom().saturating_sub(1)),
        },
        Side::Bottom => LogicPoint {
            x: exit_pt.x.clamp(next.left(), next.right().saturating_sub(1)),
            y: next.bottom().saturating_sub(1),
        },
        Side::Top => LogicPoint {
            x: exit_pt.x.clamp(next.left(), next.right().saturating_sub(1)),
            y: next.top(),
        },
    }
}
