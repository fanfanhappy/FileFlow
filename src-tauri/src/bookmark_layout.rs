//! Screen-local logical layout, converted to physical bounds only at the boundary.
use super::dropzone::Bookmark;
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct Screen {
    pub id: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub primary: bool,
}
#[derive(Clone, Debug)]
pub struct Placement {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub compact: bool,
    pub note: String,
    pub monitor: String,
}
#[derive(Clone, Copy, Debug)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}
impl Rect {
    fn intersects(self, other: Self) -> bool {
        self.x < other.x + other.w + 3.
            && other.x < self.x + self.w + 3.
            && self.y < other.y + other.h + 3.
            && other.y < self.y + self.h + 3.
    }
    fn contains(self, other: Self) -> bool {
        self.x <= other.x + 0.01
            && self.y <= other.y + 0.01
            && self.x + self.w + 0.01 >= other.x + other.w
            && self.y + self.h + 0.01 >= other.y + other.h
    }
}
pub fn parse_size_scale(size: &str) -> Option<f64> {
    match size {
        "compact" => Some(0.85),
        "standard" => Some(1.0),
        "large" => Some(1.25),
        _ => size
            .strip_prefix("scale:")
            .and_then(|v| v.parse::<u8>().ok())
            .filter(|v| (80..=140).contains(v))
            .map(|v| f64::from(v) / 100.0),
    }
}
fn dimensions(b: &Bookmark, expanded: bool, compact: bool) -> (f64, f64) {
    if compact || b.size == "compact" {
        return if expanded {
            (206., 108.)
        } else if b.edge == "top" {
            (72., 30.)
        } else {
            (30., 72.)
        };
    }
    let scale = parse_size_scale(&b.size).unwrap_or(1.0);
    if expanded {
        ((236. * scale).round(), (126. * scale).round())
    } else {
        let thin = (34. * scale).round();
        let long = (84. * scale).round();
        if b.edge == "top" {
            (long, thin)
        } else {
            (thin, long)
        }
    }
}
fn anchor(b: &Bookmark, width: f64, height: f64, w: f64, h: f64) -> Rect {
    let margin = if width.min(height) < 240. {
        4.
    } else if width.min(height) < 400. {
        8.
    } else {
        16.
    };
    let along = if b.edge == "top" { width } else { height };
    let extent = if b.edge == "top" { w } else { h };
    let start = (along * f64::from(b.position) / 100. - extent / 2.)
        .clamp(margin, (along - extent - margin).max(margin));
    match b.edge.as_str() {
        "left" => Rect {
            x: 0.,
            y: start,
            w,
            h,
        },
        "top" => Rect {
            x: start,
            y: 0.,
            w,
            h,
        },
        _ => Rect {
            x: width - w,
            y: start,
            w,
            h,
        },
    }
}
fn find_slot(
    b: &Bookmark,
    w: f64,
    h: f64,
    area: (f64, f64),
    desired: Rect,
    used: &[Rect],
) -> Option<Rect> {
    let (aw, ah) = area;
    if w > aw || h > ah {
        return None;
    }
    let top = b.edge == "top";
    let extent = if top { w } else { h };
    let length = if top { aw } else { ah };
    let preferred = if top { desired.x } else { desired.y };
    let margin = if length < 240. {
        4.
    } else if length < 400. {
        8.
    } else {
        16.
    };
    let high = (length - extent - margin).max(0.);
    let low = margin.min(high);
    let mut along = vec![preferred.clamp(low, high), low, high];
    let mut depths = vec![0.];
    for r in used {
        let (start, end, depth) = if top {
            (r.x, r.x + r.w, r.y + r.h)
        } else if b.edge == "left" {
            (r.y, r.y + r.h, r.x + r.w)
        } else {
            (r.y, r.y + r.h, aw - r.x)
        };
        along.push((end + 8.).clamp(low, high));
        along.push((start - extent - 8.).clamp(low, high));
        along.push((end + 4.).clamp(low, high));
        along.push((start - extent - 4.).clamp(low, high));
        depths.push(depth + 4.);
    }
    along.sort_by(|a, b| (a - preferred).abs().total_cmp(&(b - preferred).abs()));
    depths.sort_by(f64::total_cmp);
    for depth in depths {
        for &start in &along {
            let r = if top {
                Rect {
                    x: start,
                    y: depth,
                    w,
                    h,
                }
            } else if b.edge == "left" {
                Rect {
                    x: depth,
                    y: start,
                    w,
                    h,
                }
            } else {
                Rect {
                    x: aw - depth - w,
                    y: start,
                    w,
                    h,
                }
            };
            if r.x >= 0.
                && r.y >= 0.
                && r.x + w <= aw + 0.001
                && r.y + h <= ah + 0.001
                && !used.iter().any(|&other| r.intersects(other))
            {
                return Some(r);
            }
        }
    }
    None
}
fn collapsed(
    items: &[&Bookmark],
    area: (f64, f64),
    compact: bool,
) -> Option<HashMap<String, Rect>> {
    let mut result = HashMap::new();
    let mut used = vec![];
    let mut cursors = HashMap::new();
    for edge in ["left", "right", "top"] {
        let group: Vec<_> = items.iter().filter(|b| b.edge == edge).collect();
        if let Some(first) = group.first() {
            let length = if edge == "top" { area.0 } else { area.1 };
            let extent = |b: &&&Bookmark| {
                let (w, h) = dimensions(b, false, compact);
                if edge == "top" {
                    w
                } else {
                    h
                }
            };
            let total =
                group.iter().map(extent).sum::<f64>() + 8. * group.len().saturating_sub(1) as f64;
            let margin = if length < 240. {
                4.
            } else if length < 400. {
                8.
            } else {
                16.
            };
            let start = (length * f64::from(first.position) / 100. - extent(first) / 2.)
                .clamp(margin, (length - total - margin).max(margin));
            cursors.insert(edge.to_string(), start);
        }
    }
    for b in items {
        let (w, h) = dimensions(b, false, compact);
        let mut desired = anchor(b, area.0, area.1, w, h);
        let cursor = cursors.get_mut(&b.edge)?;
        if b.edge == "top" {
            desired.x = *cursor;
            *cursor += w + 8.;
        } else {
            desired.y = *cursor;
            *cursor += h + 8.;
        }
        let r = find_slot(b, w, h, area, desired, &used)?;
        used.push(r);
        result.insert(b.id.clone(), r);
    }
    Some(result)
}
fn arranged(
    items: &[&Bookmark],
    area: (f64, f64),
    base: &HashMap<String, Rect>,
    expanded: &HashMap<String, bool>,
    compact: bool,
) -> Option<HashMap<String, Rect>> {
    let mut result = HashMap::new();
    let mut used = vec![];
    // Expanded targets retain the entire collapsed hit area, including near corners.
    for b in items.iter().filter(|b| expanded.get(&b.id) == Some(&true)) {
        let old = base[&b.id];
        let (w, h) = dimensions(b, true, compact);
        if w > area.0 || h > area.1 {
            return None;
        }
        let x = if b.edge == "right" {
            old.x + old.w - w
        } else {
            old.x
        };
        let r = Rect {
            x: x.clamp(0., area.0 - w),
            y: old.y.clamp(0., area.1 - h),
            w,
            h,
        };
        if !r.contains(old) || used.iter().any(|&o| r.intersects(o)) {
            return None;
        }
        used.push(r);
        result.insert(b.id.clone(), r);
    }
    for b in items.iter().filter(|b| expanded.get(&b.id) != Some(&true)) {
        let (w, h) = dimensions(b, false, compact);
        let r = find_slot(b, w, h, area, base[&b.id], &used)?;
        used.push(r);
        result.insert(b.id.clone(), r);
    }
    Some(result)
}
pub fn plan(
    items: &[Bookmark],
    screens: &[Screen],
    expanded: &HashMap<String, bool>,
) -> Result<HashMap<String, Placement>, String> {
    let primary = screens
        .iter()
        .find(|s| s.primary)
        .or(screens.first())
        .ok_or("未找到可用显示器")?;
    let mut result = HashMap::new();
    for screen in screens {
        if !screen.scale.is_finite()
            || screen.scale <= 0.
            || screen.width == 0
            || screen.height == 0
        {
            return Err("显示器工作区或缩放无效".into());
        }
        let group: Vec<_> = items
            .iter()
            .filter(|b| b.visible)
            .filter(|b| {
                screens
                    .iter()
                    .find(|s| Some(&s.id) == b.monitor.as_ref())
                    .unwrap_or(primary)
                    .id
                    == screen.id
            })
            .collect();
        if group.is_empty() {
            continue;
        }
        let area = (
            f64::from(screen.width) / screen.scale,
            f64::from(screen.height) / screen.scale,
        );
        let normal = collapsed(&group, area, false);
        let wrapped = normal.as_ref().is_none_or(|layout| {
            group.iter().any(|b| {
                let r = layout[&b.id];
                match b.edge.as_str() {
                    "left" => r.x > 1.,
                    "top" => r.y > 1.,
                    _ => area.0 - r.x - r.w > 1.,
                }
            })
        });
        let (base, base_compact) = if wrapped {
            collapsed(&group, area, true)
                .map(|p| (p, true))
                .or_else(|| normal.map(|p| (p, false)))
        } else {
            normal.map(|p| (p, false))
        }
        .ok_or("屏幕可用区域过小，无法容纳书签；请从设置隐藏部分入口")?;
        let (layout, compact) = arranged(&group, area, &base, expanded, base_compact)
            .map(|p| (p, base_compact))
            .or_else(|| arranged(&group, area, &base, expanded, true).map(|p| (p, true)))
            .ok_or("当前屏幕无法完整展开，请先收起其他书签或在主窗口查看")?;
        for b in group {
            let r = layout[&b.id];
            let width = (r.w * screen.scale)
                .round()
                .max(1.)
                .min(f64::from(screen.width)) as u32;
            let height = (r.h * screen.scale)
                .round()
                .max(1.)
                .min(f64::from(screen.height)) as u32;
            let x = (r.x * screen.scale)
                .round()
                .clamp(0., f64::from(screen.width - width)) as i32
                + screen.x;
            let y = (r.y * screen.scale)
                .round()
                .clamp(0., f64::from(screen.height - height)) as i32
                + screen.y;
            let mut notes = vec![];
            if b.monitor
                .as_ref()
                .is_some_and(|id| !screens.iter().any(|s| &s.id == id))
            {
                notes.push("原显示器未连接，暂用主屏");
            }
            if compact && b.size != "compact" {
                notes.push("空间不足，自动紧凑排列");
            }
            let edge_depth = match b.edge.as_str() {
                "left" => r.x,
                "top" => r.y,
                _ => area.0 - r.x - r.w,
            };
            if edge_depth > 1. {
                notes.push("空间不足，向内分列");
            }
            result.insert(
                b.id.clone(),
                Placement {
                    x,
                    y,
                    width,
                    height,
                    compact: compact || b.size == "compact",
                    note: notes.join("；"),
                    monitor: screen.id.clone(),
                },
            );
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn items(edge: &str, size: &str) -> Vec<Bookmark> {
        (1..=4)
            .map(|id| Bookmark {
                id: id.to_string(),
                short_name: "办公".into(),
                size: size.into(),
                monitor: None,
                profile_id: Some(format!("p{id}")),
                edge: edge.into(),
                color: "blue".into(),
                position: 92,
                visible: true,
                auto_execute: false,
            })
            .collect()
    }
    fn screen(w: u32, h: u32, scale: f64) -> Screen {
        Screen {
            id: "主屏".into(),
            x: 0,
            y: 0,
            width: w,
            height: h,
            scale,
            primary: true,
        }
    }
    fn check(layout: &HashMap<String, Placement>, screens: &[Screen]) {
        for r in layout.values() {
            let s = screens.iter().find(|s| s.id == r.monitor).unwrap();
            assert!(
                r.x >= s.x
                    && r.y >= s.y
                    && i64::from(r.x) + i64::from(r.width) <= i64::from(s.x) + i64::from(s.width)
                    && i64::from(r.y) + i64::from(r.height) <= i64::from(s.y) + i64::from(s.height),
                "outside {r:?} {s:?}"
            );
        }
        let rows: Vec<_> = layout.values().collect();
        for i in 0..rows.len() {
            for b in &rows[i + 1..] {
                let a = rows[i];
                if a.monitor == b.monitor {
                    assert!(
                        a.x + a.width as i32 <= b.x
                            || b.x + b.width as i32 <= a.x
                            || a.y + a.height as i32 <= b.y
                            || b.y + b.height as i32 <= a.y,
                        "overlap {a:?} {b:?}"
                    );
                }
            }
        }
    }
    #[test]
    fn resolution_and_dpi_matrix_stays_visible_and_keeps_drop_targets() {
        for (w, h) in [
            (640, 480),
            (1024, 768),
            (1280, 720),
            (1920, 1080),
            (3840, 2160),
        ] {
            for scale in [1., 1.25, 1.5, 1.75, 2., 2.5, 3., 4.] {
                for edge in ["left", "right", "top"] {
                    for size in ["standard", "compact"] {
                        let screens = [screen(w, h, scale)];
                        let items = items(edge, size);
                        let base = plan(&items, &screens, &HashMap::new())
                            .unwrap_or_else(|e| panic!("{w}x{h} @ {scale} {edge} {size}: {e}"));
                        check(&base, &screens);
                        if f64::from(w) / scale < 320. || f64::from(h) / scale < 240. {
                            continue;
                        }
                        for id in ["1", "2", "3", "4"] {
                            let open = plan(&items, &screens, &HashMap::from([(id.into(), true)]))
                                .unwrap();
                            check(&open, &screens);
                            let a = &open[id];
                            let b = &base[id];
                            assert!(
                                a.x <= b.x
                                    && a.y <= b.y
                                    && a.x + a.width as i32 >= b.x + b.width as i32
                                    && a.y + a.height as i32 >= b.y + b.height as i32,
                                "drop anchor moved: {a:?} {b:?}"
                            );
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn compact_preference_and_automatic_compact_are_distinct() {
        let big = [screen(1920, 1080, 1.5)];
        let normal = plan(&items("right", "standard"), &big, &HashMap::new()).unwrap();
        assert_eq!((normal["1"].width, normal["1"].height), (51, 126));
        assert!(!normal["1"].compact);
        let compact = plan(&items("right", "compact"), &big, &HashMap::new()).unwrap();
        assert_eq!((compact["1"].width, compact["1"].height), (45, 108));
        let small = [screen(1280, 720, 2.)];
        let automatic = plan(&items("right", "standard"), &small, &HashMap::new()).unwrap();
        check(&automatic, &small);
        assert!(automatic.values().all(|r| r.compact));
        assert!(automatic["1"].note.contains("自动紧凑"));
    }
    #[test]
    fn negative_origins_fractional_scaling_and_monitor_disconnect_keep_preferences() {
        let mut second = screen(1536, 864, 1.25);
        second.id = "副屏".into();
        second.x = -1536;
        second.y = -211;
        second.primary = false;
        let mut items = items("top", "standard");
        for b in &mut items {
            b.monitor = Some("副屏".into());
        }
        let displays = [screen(1920, 1080, 1.5), second];
        let before = plan(&items, &displays, &HashMap::new()).unwrap();
        check(&before, &displays);
        assert!(before.values().all(|r| r.x < 0));
        let primary = [screen(1280, 720, 2.)];
        let fallback = plan(&items, &primary, &HashMap::new()).unwrap();
        check(&fallback, &primary);
        assert!(fallback.values().all(|r| r.note.contains("原显示器未连接")));
        assert_eq!(items[0].monitor.as_deref(), Some("副屏"));
        let returned = plan(&items, &displays, &HashMap::new()).unwrap();
        assert_eq!(returned["1"].monitor, "副屏");
    }
    #[test]
    fn different_edges_and_primary_change_never_overlap() {
        for scale in [1., 1.25, 2.] {
            let mut items = items("right", "standard");
            for (b, edge) in items.iter_mut().zip(["top", "left", "right", "top"]) {
                b.edge = edge.into();
                b.position = 8;
            }
            let displays = [screen(1280, 720, scale)];
            for id in ["1", "2", "3", "4"] {
                check(
                    &plan(&items, &displays, &HashMap::from([(id.into(), true)])).unwrap(),
                    &displays,
                );
            }
            let mut new_primary = screen(1024, 768, 1.25);
            new_primary.id = "新主屏".into();
            new_primary.x = 1280;
            let mut old = displays[0].clone();
            old.primary = false;
            let displays = [old, new_primary];
            let switched = plan(&items, &displays, &HashMap::new()).unwrap();
            check(&switched, &displays);
            assert!(switched.values().all(|r| r.monitor == "新主屏"));
        }
    }
    #[test]
    fn hidden_bookmarks_do_not_reserve_space_and_invalid_displays_fail_safely() {
        let mut items = items("right", "standard");
        items[0].visible = false;
        let displays = [screen(1920, 1080, 1.)];
        let layout = plan(&items, &displays, &HashMap::new()).unwrap();
        assert_eq!(layout.len(), 3);
        assert!(!layout.contains_key("1"));
        assert!(plan(&items, &[], &HashMap::new()).is_err());
        assert!(plan(&items, &[screen(1920, 1080, 0.)], &HashMap::new()).is_err());
    }
}
