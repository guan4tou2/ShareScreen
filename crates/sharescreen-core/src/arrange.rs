//! F12：可拖曳螢幕排列編輯器（純邏輯）。
//!
//! 與 Windows 顯示器設定一致的行為：
//! - 三個螢幕方塊以岩本處技可自由拖曳（含上／下、左／右與負座標）。
//! - 邊緣吸附：拖曳 delta 經 [`ArrangeEdit::drag`] 時，與其它螢幕邊緣的
//!   潛在共享邊以 [`SNAP_PX`] 內計算最小位移吸附。
//! - 驗證：重疊、非法尺寸、不連通（排列之內僅包含互相無共享邊界接觸
//!   的分組）。
//! - 套用：先產生釋放輸入［ effects::Effect::ReleaseAllInputs ］，再
//!   原子替換拓撲（effect::ApplyTopology）與保存設定。
//! - 還原預設：依 [`ArrangeLayout::default_for`] 回出建議配置。
//! - 取消：回上次套用之佈局。

use serde::{Deserialize, Serialize};

use crate::config::{AppConfig, DisplayProfile};
use crate::effects::Effect;
use crate::topology::{Display, DisplayId, DisplaySet, LogicalRect, LogicalSize};
use crate::types::Millis;

/// 吸附距離（邏輯 px 內視為同一邊）。
pub const SNAP_PX: i64 = 24;

/// 排列中的螢幕方塊。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArrangeBlock {
    /// 穩定 id。
    pub id: DisplayId,
    /// 人類可讀名。
    pub name: String,
    /// 尺寸（固定，不隨拖曳縮放）。
    pub width: i64,
    /// 高度。
    pub height: i64,
    /// 目前位置。
    pub x: i64,
    /// y（可為負）。
    pub y: i64,
    /// 縮放比 ×100。
    pub ppi: u32,
    /// Legacy JSON key: selected Mac extension receiver, not a monitor brand.
    pub dell: bool,
}

impl ArrangeBlock {
    /// 幾何矩形。
    pub const fn rect(&self) -> LogicalRect {
        LogicalRect {
            x: self.x,
            y: self.y,
            size: LogicalSize {
                width: self.width,
                height: self.height,
            },
        }
    }

    fn to_profile(&self) -> Result<DisplayProfile, ArrangeError> {
        if self.width <= 0 || self.height <= 0 {
            return Err(ArrangeError::InvalidSize(self.name.clone()));
        }
        Ok(DisplayProfile {
            stable_id: self.id.clone(),
            name: self.name.clone(),
            logical: (self.x, self.y, self.width, self.height),
            ppi: self.ppi,
            dell: self.dell,
        })
    }
}

/// 排列驗證錯誤。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ArrangeError {
    /// 僅存在一台。
    #[error("至少需要一台螢幕")]
    Empty,
    /// 方塊數超過上限（8）。
    #[error("螢幕數超過上限：Mac 與 Windows 合計最多 8 個")]
    TooMany,
    /// 未知 id 的操作。
    #[error("未知的螢幕 id：{0}")]
    UnknownId(String),
    /// 重疊。
    #[error("螢幕 {0} 與 {1} 重疊，套用被拒")]
    Overlap(String, String),
    /// 尺寸。
    #[error("非法顯示器尺寸：{0}")]
    InvalidSize(String),
    /// 螢幕彼此斷開（無任何相鄰接觸的兩個以上分組）。
    #[error("排列不連通：螢幕需至少透過共享邊界相連（可部分重疊 span）")]
    Disconnected,
    /// Dell 標記重複。
    #[error("一次只能選擇一個 Mac 延伸接收螢幕")]
    MultipleDell,
}

/// 編輯狀態：目前 drag 中的 blocks 與上次套用的（可回滾）baseline。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArrangeLayout {
    /// 方塊。
    pub blocks: Vec<ArrangeBlock>,
}

impl ArrangeLayout {
    /// 以顯示器實測幾何初始化（OS 決定初始位置）。
    pub fn from_display_set(ds: &DisplaySet) -> Self {
        let mut blocks = Vec::new();
        let mut push = |d: &Display, dell: bool| {
            let is_dell = d.id.as_str() == "dell";
            blocks.push(ArrangeBlock {
                id: d.id.clone(),
                name: d.name.clone(),
                width: d.logical.size.width,
                height: d.logical.size.height,
                x: d.logical.x,
                y: d.logical.y,
                ppi: d.ppi.scaled,
                dell: dell || is_dell,
            });
        };
        push(&ds.mac, false);
        push(&ds.latitude, false);
        if let Some(dell) = &ds.dell {
            push(dell, true);
        }
        ArrangeLayout { blocks }
    }

    /// 預設排列（「還原預設」）：Mac 左、Latitude 右、Dell 在 Latitude 上方。
    pub fn default_for(ds: &DisplaySet) -> Self {
        let mut layout = Self::from_display_set(ds);
        if let Some(mac) = layout.blocks.iter_mut().find(|b| b.id == ds.mac.id) {
            mac.x = 0;
            mac.y = 0;
        }
        let mac_w = ds.mac.logical.size.width;
        if let Some(lat) = layout.blocks.iter_mut().find(|b| b.id == ds.latitude.id) {
            lat.x = mac_w;
            lat.y = 0;
        }
        if let Some(dell) = &ds.dell {
            let dell_h = dell.logical.size.height;
            if let Some(dblk) = layout.blocks.iter_mut().find(|b| b.dell) {
                dblk.x = mac_w;
                dblk.y = -dell_h;
            }
        }
        layout
    }
}

/// 拖曳吸附編輯器（deterministic、可測試）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArrangeEdit {
    /// 上次套用之佈局（baseline）。
    baseline: ArrangeLayout,
    /// 編輯中的佈局。
    working: ArrangeLayout,
}

impl ArrangeEdit {
    /// 以兩份佈局直接建立（baseline + 已編輯 working）。FFI 用。
    pub fn from_layouts(baseline: ArrangeLayout, working: ArrangeLayout) -> Self {
        ArrangeEdit { baseline, working }
    }

    /// 以目前 OS 回報佈局建立。
    pub fn new(ds: &DisplaySet) -> Self {
        let l = ArrangeLayout::from_display_set(ds);
        ArrangeEdit {
            baseline: l.clone(),
            working: l,
        }
    }

    /// 設定 working 佈局（編輯器狀態；baseline 不變）。
    pub fn set_working(&mut self, l: ArrangeLayout) {
        self.working = l;
    }

    /// 直接以 working 讀取（唯讀）。
    pub fn working_layout(&self) -> &ArrangeLayout {
        &self.working
    }

    /// 目前編輯中佈局。
    pub fn working(&self) -> &ArrangeLayout {
        &self.working
    }

    /// 上次套用之佈局。
    pub fn baseline(&self) -> &ArrangeLayout {
        &self.baseline
    }

    /// 還原為上次套用之排列（取消編輯）。
    pub fn cancel(&mut self) {
        self.working = self.baseline.clone();
    }

    /// 拖曳 delta；對其他方塊做邊緣吸附（無重疊預防：吸附後仍重疊時
    ///則回不動作）。
    pub fn drag(&mut self, id: &DisplayId, dx: i64, dy: i64) -> Result<(), ArrangeError> {
        Self::validate_geometry(&self.working.blocks)?;
        if dx.unsigned_abs() > LogicalRect::MAX_COORD as u64
            || dy.unsigned_abs() > LogicalRect::MAX_COORD as u64
        {
            return Err(ArrangeError::InvalidSize("拖曳距離超出範圍".into()));
        }
        if id.as_str().is_empty() {
            return Err(ArrangeError::UnknownId(id.as_str().into()));
        }
        let idx = self
            .working
            .blocks
            .iter()
            .position(|b| b.id == *id)
            .ok_or_else(|| ArrangeError::UnknownId(id.as_str().to_string()))?;
        let _snap_target = (&self.working.blocks, idx);
        let others: Vec<ArrangeBlock> = self
            .working
            .blocks
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != idx)
            .map(|(_, b)| b.clone())
            .collect();
        let me = self.working.blocks.get(idx).expect("block").clone();
        let (sx, sy) = snap_delta(&me, &others, dx, dy);
        let mut candidate = me.clone();
        candidate.x = me.x + sx;
        candidate.y = me.y + sy;
        Self::validate_geometry(&[candidate])?;
        self.working.blocks[idx].x = me.x + sx;
        self.working.blocks[idx].y = me.y + sy;
        Ok(())
    }

    /// Magnetic preview uses a canvas-scaled radius; dropping attaches to the nearest
    /// usable edge. This edits only the draft, and never moves another display.
    pub fn magnetic_drag(
        &mut self,
        id: &DisplayId,
        dx: i64,
        dy: i64,
        radius: i64,
        attach: bool,
    ) -> Result<bool, ArrangeError> {
        Self::validate_geometry(&self.working.blocks)?;
        if self.working.blocks.len() > 8
            || !(0..=LogicalRect::MAX_COORD).contains(&radius)
            || dx.unsigned_abs() > LogicalRect::MAX_COORD as u64
            || dy.unsigned_abs() > LogicalRect::MAX_COORD as u64
        {
            return Err(ArrangeError::InvalidSize("拖曳距離超出範圍".into()));
        }
        let idx = self
            .working
            .blocks
            .iter()
            .position(|b| b.id == *id)
            .ok_or_else(|| ArrangeError::UnknownId(id.as_str().into()))?;
        let me = self.working.blocks[idx].clone();
        let raw = (me.x + dx, me.y + dy);
        let others: Vec<_> = self
            .working
            .blocks
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != idx)
            .map(|(_, b)| b.clone())
            .collect();
        let valid_before = self.validate().is_ok();
        let mut candidates = Vec::new();
        // Include obstacle boundaries on the tangential axis so a third display
        // cannot obstruct snapping, and a moved bridge can still connect both sides.
        for o in &others {
            let mut ys = vec![
                raw.1.clamp(o.y - me.height + 1, o.y + o.height - 1),
                o.y,
                o.y + o.height - me.height,
            ];
            let mut xs = vec![
                raw.0.clamp(o.x - me.width + 1, o.x + o.width - 1),
                o.x,
                o.x + o.width - me.width,
            ];
            for obstacle in &others {
                ys.extend([obstacle.y - me.height, obstacle.y + obstacle.height]);
                xs.extend([obstacle.x - me.width, obstacle.x + obstacle.width]);
            }
            for x in [o.x - me.width, o.x + o.width] {
                for &y in &ys {
                    candidates.push((x, y));
                }
            }
            for y in [o.y - me.height, o.y + o.height] {
                for &x in &xs {
                    candidates.push((x, y));
                }
            }
        }
        candidates.push(raw);
        let distance = |(x, y): (i64, i64)| -> u128 {
            let a = i128::from(x) - i128::from(raw.0);
            let b = i128::from(y) - i128::from(raw.1);
            (a * a + b * b) as u128
        };
        let mut options = Vec::new();
        for (x, y) in candidates {
            let mut candidate = me.clone();
            candidate.x = x;
            candidate.y = y;
            let rect = candidate.rect();
            if !rect.is_safe()
                || others
                    .iter()
                    .any(|o| rect.intersection(&o.rect()).is_some())
                || !others.iter().any(|o| Self::are_adjacent(&rect, &o.rect()))
            {
                continue;
            }
            let d = distance((x, y));
            if !attach && d > (radius as u128).pow(2) {
                continue;
            }
            let mut blocks = self.working.blocks.clone();
            blocks[idx] = candidate;
            let connected = Self::validate_blocks(&blocks).is_ok();
            options.push((!connected, d, x, y));
        }
        // At drop prefer a complete traversable arrangement. Preview prefers the
        // nearest contact within the visual radius, avoiding jumps to a distant edge.
        options.sort_by_key(|&(disconnected, d, x, y)| (attach && disconnected, d, x, y));
        let target = options
            .first()
            .filter(|&&(disconnected, _, _, _)| !(attach && valid_before && disconnected))
            .map(|&(_, _, x, y)| (x, y));
        if let Some((mut x, mut y)) = target {
            // Once the touching side is chosen, align nearby top/bottom or
            // left/right edges as a second magnetic axis, without creating a collision.
            let mut aligned = Vec::new();
            for o in &others {
                // A display may already touch an upper/lower bridge while a
                // small side gap still blocks the intended direct crossing.
                // Include facing edges on the second axis, not just alignment.
                if y < o.y + o.height && o.y < y + me.height {
                    for tx in [o.x - me.width, o.x + o.width] {
                        if tx != x && (tx - x).abs() <= radius {
                            aligned.push((tx, y));
                        }
                    }
                }
                if x < o.x + o.width && o.x < x + me.width {
                    for ty in [o.y - me.height, o.y + o.height] {
                        if ty != y && (ty - y).abs() <= radius {
                            aligned.push((x, ty));
                        }
                    }
                }
                if x == o.x - me.width || x == o.x + o.width {
                    for ty in [o.y, o.y + o.height - me.height] {
                        if (ty - y).abs() <= radius {
                            aligned.push((x, ty));
                        }
                    }
                }
                if y == o.y - me.height || y == o.y + o.height {
                    for tx in [o.x, o.x + o.width - me.width] {
                        if (tx - x).abs() <= radius {
                            aligned.push((tx, y));
                        }
                    }
                }
            }
            let mut current = self.working.blocks.clone();
            current[idx].x = x;
            current[idx].y = y;
            let preserve_connected = attach && Self::validate_blocks(&current).is_ok();
            let anchors = others
                .iter()
                .filter(|o| Self::are_adjacent(&current[idx].rect(), &o.rect()))
                .collect::<Vec<_>>();
            aligned.sort_by_key(|&point| {
                let mut block = me.clone();
                block.x = point.0;
                block.y = point.1;
                let contacts = others
                    .iter()
                    .filter(|o| Self::are_adjacent(&block.rect(), &o.rect()))
                    .count();
                (std::cmp::Reverse(contacts), distance(point), point)
            });
            for (ax, ay) in aligned {
                let mut candidate = me.clone();
                candidate.x = ax;
                candidate.y = ay;
                let rect = candidate.rect();
                if !rect.is_safe()
                    || !anchors.iter().all(|o| Self::are_adjacent(&rect, &o.rect()))
                    || others
                        .iter()
                        .any(|o| rect.intersection(&o.rect()).is_some())
                    || !others.iter().any(|o| Self::are_adjacent(&rect, &o.rect()))
                {
                    continue;
                }
                current[idx] = candidate;
                if preserve_connected && Self::validate_blocks(&current).is_err() {
                    continue;
                }
                x = ax;
                y = ay;
                break;
            }
            self.working.blocks[idx].x = x;
            self.working.blocks[idx].y = y;
            return Ok(true);
        }
        let mut candidate = me.clone();
        candidate.x = raw.0;
        candidate.y = raw.1;
        // Free movement is a preview only. If no legal drop exists, retain the
        // previous position instead of committing an overlap or breaking a valid layout.
        if (!attach || others.is_empty())
            && candidate.rect().is_safe()
            && !others
                .iter()
                .any(|o| candidate.rect().intersection(&o.rect()).is_some())
        {
            self.working.blocks[idx] = candidate;
        }
        Ok(false)
    }

    /// 驗證佈局：重疊、不連通、Dell 重複以及進一步的規則檢查。
    pub fn validate(&self) -> Result<(), ArrangeError> {
        Self::validate_blocks(&self.working.blocks)
    }

    /// blocks 純函式驗證。
    pub fn validate_blocks(blocks: &[ArrangeBlock]) -> Result<(), ArrangeError> {
        Self::validate_geometry(blocks)?;
        if blocks.is_empty() {
            return Err(ArrangeError::Empty);
        }
        if blocks.len() > 8 {
            return Err(ArrangeError::TooMany);
        }
        let mut dell = 0;
        for b in blocks {
            if b.width <= 0 || b.height <= 0 {
                return Err(ArrangeError::InvalidSize(b.name.clone()));
            }
            if b.dell {
                dell += 1;
            }
        }
        if dell > 1 {
            return Err(ArrangeError::MultipleDell);
        }
        for i in 0..blocks.len() {
            for j in (i + 1)..blocks.len() {
                if blocks[i].rect().intersection(&blocks[j].rect()).is_some() {
                    return Err(ArrangeError::Overlap(
                        blocks[i].name.clone(),
                        blocks[j].name.clone(),
                    ));
                }
            }
        }
        // 不連通：並查（union-find）。相鄰＝共享一段 ≥ 1 的邊界接觸。
        let mut parent: Vec<usize> = (0..blocks.len()).collect();
        fn find(p: &mut Vec<usize>, x: usize) -> usize {
            if p[x] == x {
                return x;
            }
            let r = find(p, p[x]);
            p[x] = r;
            r
        }
        let union = |p: &mut Vec<usize>, a: usize, b: usize| {
            let ra = find(p, a);
            let rb = find(p, b);
            p[ra] = rb;
        };
        for i in 0..blocks.len() {
            for j in (i + 1)..blocks.len() {
                if Self::are_adjacent(&blocks[i].rect(), &blocks[j].rect()) {
                    union(&mut parent, i, j);
                }
            }
        }
        let root = find(&mut parent, 0);
        for i in 1..blocks.len() {
            if find(&mut parent, i) != root {
                return Err(ArrangeError::Disconnected);
            }
        }
        Ok(())
    }

    fn validate_geometry(blocks: &[ArrangeBlock]) -> Result<(), ArrangeError> {
        let mut seen = std::collections::HashSet::new();
        for b in blocks {
            if !b.rect().is_safe()
                || !(crate::topology::Ppi { scaled: b.ppi }).is_valid()
                || !seen.insert(&b.id)
            {
                return Err(ArrangeError::InvalidSize(format!(
                    "{}：座標、尺寸、縮放或識別碼無效",
                    b.name
                )));
            }
        }
        Ok(())
    }

    /// 兩矩形是否共用 ≥ 1 的邊界接觸（非空 span）。
    pub fn are_adjacent(a: &LogicalRect, b: &LogicalRect) -> bool {
        // 垂直：一方右緣守另一方左緣，y span 重疊
        if a.right() == b.left() || b.right() == a.left() {
            let y0 = a.y.max(b.y);
            let y1 = a.bottom().min(b.bottom());
            if y1 > y0 {
                return true;
            }
        }
        // 水平
        if a.bottom() == b.top() || b.bottom() == a.top() {
            let x0 = a.x.max(b.x);
            let x1 = a.right().min(b.right());
            if x1 > x0 {
                return true;
            }
        }
        false
    }

    /// 吸附後拖曳到固定位置（供 Swing UI 直接設置；不回不動作）。
    pub fn set_position(&mut self, id: &DisplayId, x: i64, y: i64) -> Result<(), ArrangeError> {
        let idx = self
            .working
            .blocks
            .iter()
            .position(|b| b.id == *id)
            .ok_or_else(|| ArrangeError::UnknownId(id.as_str().to_string()))?;
        self.working.blocks[idx].x = x;
        self.working.blocks[idx].y = y;
        Ok(())
    }

    /// 套用（需先驗證通過）：產生 ordered effects —
    /// ReleaseAllInputs → ApplyTopology → SaveConfig。
    pub fn apply(
        &self,
        gen: u64,
        cfg_now: &AppConfig,
        now: Millis,
    ) -> Result<Vec<Effect>, ArrangeError> {
        self.validate()?;
        let mut cfg = cfg_now.clone();
        let mut profiles = Vec::new();
        for b in &self.working.blocks {
            profiles.push(b.to_profile()?);
        }
        cfg.displays = profiles;
        cfg.set_saved_at(now);
        let json = cfg
            .to_json()
            .map_err(|e| ArrangeError::InvalidSize(format!("設定序列化：{e}")))?;
        Ok(vec![
            Effect::ReleaseAllInputs,
            Effect::ApplyTopology { generation: gen },
            Effect::SaveConfig { json },
            Effect::UiState(crate::config::UiState {
                state_token: "topology-applied".into(),
                message: "排列已套用".into(),
            }),
        ])
    }

    /// 套用完成後（宿主執行 effects 成功）由宿主 commit baseline。
    pub fn commit(&mut self) {
        self.baseline = self.working.clone();
    }

    /// 佈局轉為 DisplaySet（不做幾何驗證）。
    pub fn to_display_set(&self) -> Result<DisplaySet, ArrangeError> {
        let mut mac = None;
        let mut latitude = None;
        let mut dell = None;
        for b in &self.working.blocks {
            if b.width <= 0 || b.height <= 0 {
                return Err(ArrangeError::InvalidSize(b.name.clone()));
            }
            let d = Display {
                id: b.id.clone(),
                name: b.name.clone(),
                logical: b.rect(),
                ppi: crate::topology::Ppi { scaled: b.ppi },
            };
            if b.dell {
                dell = Some(d);
            } else if mac.is_none() {
                mac = Some(d);
            } else {
                latitude = Some(d);
            }
        }
        Ok(DisplaySet {
            mac: mac.ok_or(ArrangeError::Empty)?,
            latitude: latitude.ok_or_else(|| ArrangeError::UnknownId("latitude".into()))?,
            dell,
        })
    }
}

/// 依 idx 拖曳 blocks[idx]（delta dx,dy），決定最終位置：
/// 1. 吸附位（snap_delta）若不與任何鄰居重疊 → 用吸附位。
/// 2. 否則原始 delta 位不重疊 → 用原始位。
/// 3. 否則保留原位（最後合法位置）。
///
/// Rust 端 `ArrangeEdit::drag` 與 FFI `ss_arrange_drag` 共用本函式，
/// 確保兩者行為一致（in place 修改 blocks[idx]，回傳實際位移）。
pub fn compute_drag(blocks: &mut [ArrangeBlock], idx: usize, dx: i64, dy: i64) -> (i64, i64) {
    let me = blocks[idx].clone();
    let others: Vec<ArrangeBlock> = blocks
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != idx)
        .map(|(_, b)| b.clone())
        .collect();
    let (sx, sy) = snap_delta(&me, &others, dx, dy);
    let overlaps = |x: i64, y: i64| -> bool {
        let cand = LogicalRect {
            x,
            y,
            size: LogicalSize {
                width: me.width,
                height: me.height,
            },
        };
        others
            .iter()
            .any(|o| o.rect().intersection(&cand).is_some())
    };
    // 1) 吸附位
    if !overlaps(me.x + sx, me.y + sy) {
        blocks[idx].x = me.x + sx;
        blocks[idx].y = me.y + sy;
        return (sx, sy);
    }
    // 2) 原始 delta 位
    if !overlaps(me.x + dx, me.y + dy) {
        blocks[idx].x = me.x + dx;
        blocks[idx].y = me.y + dy;
        return (dx, dy);
    }
    // 3) 保留原位
    (0, 0)
}

/// 邊緣吸附：與所有其他方塊的所有近邊（水平/垂直 4 向）取距離最小之
/// 一個，若 < [`SNAP_PX`] 則把 delta 拉到（對齊）該值，否則用原 delta。
pub fn snap_delta(moving: &ArrangeBlock, others: &[ArrangeBlock], dx: i64, dy: i64) -> (i64, i64) {
    let me = moving.rect();
    let candidate_left = me.x + dx;
    let candidate_top = me.y + dy;
    let mut best_x: Option<i64> = None;
    let mut best_y: Option<i64> = None;
    let mut best_dist_x = SNAP_PX;
    let mut best_dist_y = SNAP_PX;

    for o in others {
        let or = o.rect();
        for target in [
            or.left(),
            or.right() - me.size.width,
            or.left() - me.size.width,
            or.right(),
        ] {
            let d = (target - candidate_left).abs();
            if d < best_dist_x {
                best_dist_x = d;
                best_x = Some(target);
            }
        }
        for target in [
            or.top(),
            or.bottom() - me.size.height,
            or.top() - me.size.height,
            or.bottom(),
        ] {
            let d = (target - candidate_top).abs();
            if d < best_dist_y {
                best_dist_y = d;
                best_y = Some(target);
            }
        }
    }
    let new_x = best_x.unwrap_or(candidate_left);
    let new_y = best_y.unwrap_or(candidate_top);
    (new_x - me.x, new_y - me.y)
}
