//! Focus navigation (gamepad / keyboard): list of the really visible and reachable interactive elements,
//! spatial movement (up / down / left / right) and activation (virtual click at the centre).
//! Coordinates: virtual pixels 960x600, origin at the top left (y down).
use crate::input::{canvas_roots, raycast, raycast_points, Ev};
use crate::ui::{view_child_xf, view_xf, xf, Xf};
use crate::unity::*;
use crate::value::*;
use crate::Vm;
use std::sync::atomic::Ordering::Relaxed;

#[derive(Clone)]
pub struct Focusable {
    pub go: Value,
    /// x0, y0, x1, y1
    pub rect: [f32; 4],
    pub label: String,
    pub kind: &'static str,
}

pub(crate) struct ControlCache {
    revision: (u32, u64, f32),
    controls: Vec<Focusable>,
}

/// Bounding box (top-left screen space) of a node.
fn bbox(x: &Xf, vh: f32) -> [f32; 4] {
    let (c, s) = (x.rot.cos(), x.rot.sin());
    let (x0, y0) = (-x.pivot[0] * x.w, -x.pivot[1] * x.h);
    let pts = [(x0, y0), (x0 + x.w, y0), (x0 + x.w, y0 + x.h), (x0, y0 + x.h)];
    let (mut a, mut b, mut cc, mut d) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (lx, ly) in pts {
        let (sx, sy) = (lx * x.scale[0], ly * x.scale[1]);
        let (wx, wy) = (x.origin[0] + c * sx - s * sy, x.origin[1] + s * sx + c * sy);
        let wy = vh - wy;
        a = a.min(wx);
        b = b.min(wy);
        cc = cc.max(wx);
        d = d.max(wy);
    }
    [a, b, cc, d]
}

fn current_rect(vm: &Vm) -> Option<[f32; 4]> {
    vm.eng.focus_rect?;
    if !active_in_hierarchy(&vm.eng.focus) {
        return None;
    }
    let tr = with_go(&vm.eng.focus, |g| g.transform.clone())?;
    visible_rect(vm, bbox(&view_xf(vm, &tr), vm.eng.screen.1 as f32))
}

pub fn node_rect(vm: &Vm, go: &Value) -> Option<[f32; 4]> {
    if !active_in_hierarchy(go) { return None; }
    let node = with_go(go, |g| g.transform.clone())?;
    visible_rect(vm, bbox(&view_xf(vm, &node), vm.eng.screen.1 as f32))
}

fn visible_rect(vm: &Vm, r: [f32; 4]) -> Option<[f32; 4]> {
    let [x0, y0, x1, y1] = r;
    let r = [x0.max(0.0), y0.max(0.0), x1.min(vm.eng.desktop_layout.width()),
        y1.min(vm.eng.screen.1 as f32)];
    (r[2] - r[0] >= 2.0 && r[3] - r[1] >= 2.0).then_some(r)
}

fn text_under(tr: &Value, depth: usize) -> String {
    let go = go_of(tr);
    for c in with_go(&go, |g| g.comps.clone()).unwrap_or_default() {
        if let Some(t) = with_comp(&c, |k| if let CK::Text(t) = &k.k { Some(t.text.clone()) } else { None }).flatten() {
            let t: String = t.chars().filter(|c| !c.is_control()).collect();
            if !t.trim().is_empty() {
                return t;
            }
        }
    }
    if depth > 0 {
        for ch in with_tr(tr, |t| t.children.clone()).unwrap_or_default() {
            let s = text_under(&ch, depth - 1);
            if !s.is_empty() {
                return s;
            }
        }
    }
    String::new()
}

fn kind_of(vm: &mut Vm, go: &Value) -> Option<&'static str> {
    let comps = with_go(go, |g| g.comps.clone()).unwrap_or_default();
    let mut selectable = false;
    for c in &comps {
        let k = with_comp(c, |k| {
            selectable |= matches!(k.k, CK::Sel(_));
            if !k.enabled {
                return None;
            }
            match &k.k {
                CK::Sel(s) if s.interactable => Some(match s.kind {
                    SelKind::Button => "button",
                    SelKind::Slider => "slider",
                    SelKind::Toggle => "toggle",
                    SelKind::InputField => "input",
                    SelKind::Dropdown => "dropdown",
                    SelKind::Scrollbar => "scrollbar",
                }),
                _ => None,
            }
        })
        .flatten();
        if k.is_some() {
            return k;
        }
    }
    if !selectable && (vm.has_handler(go, Ev::Click) || vm.has_handler(go, Ev::Down)) {
        return Some("zone");
    }
    None
}

/// Select the reachable control containing a point, in top-left view coordinates.
pub fn select_at(vm: &mut Vm, x: f32, y: f32) -> bool {
    let hit = raycast(vm, [x, vm.eng.screen.1 as f32 - y]);
    let control = collect(vm).into_iter().rev().find(|f| within(&hit, &f.go));
    if let Some(f) = control {
        set_focus(vm, f.go, Some(f.rect));
        true
    } else {
        false
    }
}

fn collect_node(vm: &mut Vm, tr: &Value, x: Xf, vh: f32, out: &mut Vec<Focusable>) {
    let go = go_of(tr);
    if crate::ui::menu_is_parked(vm, &go, &x) {
        return;
    }
    let active = with_go(&go, |g| g.active && !g.port_hidden).unwrap_or(false);
    if !active {
        return;
    }
    if let Some(kind) = kind_of(vm, &go) {
        if let Some(rect) = visible_rect(vm, bbox(&x, vh)) {
            out.push(Focusable { go: go.clone(), rect, label: String::new(), kind });
        }
    }
    for ch in with_tr(tr, |t| t.children.clone()).unwrap_or_default() {
        if let Some(cx) = view_child_xf(vm, &x, &ch) {
            collect_node(vm, &ch, cx, vh, out);
        }
    }
}

fn within(inner: &Value, outer: &Value) -> bool {
    let mut cur = inner.clone();
    while !cur.is_null() {
        if same(&cur, outer) {
            return true;
        }
        let tr = with_go(&cur, |g| g.transform.clone()).unwrap_or(Value::Null);
        let p = with_tr(&tr, |t| t.parent.clone()).unwrap_or(Value::Null);
        cur = if p.is_null() { Value::Null } else { go_of(&p) };
    }
    false
}

fn reachable(vm: &mut Vm) -> Vec<Focusable> {
    let sh = vm.eng.screen.1 as f32;
    let roots = canvas_roots(vm);
    let mut all = vec![];
    for (_, tr) in &roots {
        let x = view_xf(vm, tr);
        collect_node(vm, tr, x, sh, &mut all);
    }
    // a modal pad (the number pad) hides everything else from the selection
    if let Some(root) = crate::numpad::modal_root(vm) {
        all.retain(|f| within(&f.go, &root));
    }
    // console mode: a control that draws nothing (a locked accessory slot, a hidden click zone) is not a stop, nor is a scrollbar
    // (cross does nothing on it, the right stick scrolls)
    let console = crate::console_mode::enabled(vm);
    if console {
        all.retain(|f| f.kind != "scrollbar" && shows_something(&f.go, 3));
    }
    let points: Vec<_> = all.iter().map(|f| {
        let (cx, cy) = center(&f.rect);
        [cx, sh - cy]
    }).collect();
    let hits = raycast_points(vm, &roots, &points);
    let mut all: Vec<Focusable> = all.into_iter().zip(hits).filter_map(|(f, hit)| {
        // console mode: a node that no pointer can touch (only what it lies on is hit) is not a stop either
        (!hit.is_null() && (within(&hit, &f.go) || !console && within(&f.go, &hit))).then_some(f)
    }).collect();
    // nor is an area that lies under other controls (the whole Adventure page is one)
    if console {
        let inside = |a: &[f32; 4], b: &[f32; 4]| a[0] >= b[0] - 2.0 && a[1] >= b[1] - 2.0 && a[2] <= b[2] + 2.0 && a[3] <= b[3] + 2.0;
        let mut areas = all.iter().map(|z| z.kind == "zone" && all.iter().any(|f| inside(&f.rect, &z.rect) && !inside(&z.rect, &f.rect))).collect::<Vec<_>>().into_iter();
        all.retain(|_| !areas.next().unwrap_or(false));
    }
    all
}

/// Whether a control or its children (down to `depth` levels) draw anything: an image with a sprite and some opacity, or a text.
fn shows_something(go: &Value, depth: u8) -> bool {
    let Some((active, comps, tr)) = with_go(go, |g| (g.active && !g.port_hidden, g.comps.clone(), g.transform.clone())) else { return false };
    if !active {
        return false;
    }
    let drawn = comps.iter().any(|c| with_comp(c, |k| k.enabled && match &k.k {
        CK::Image(i) | CK::RawImage(i) => i.color[3] > 0.05 && !i.sprite.is_null(),
        CK::Text(t) => t.color[3] > 0.05 && !t.text.trim().is_empty(),
        _ => false,
    }).unwrap_or(false));
    drawn || (depth > 0 && with_tr(&tr, |t| t.children.clone()).unwrap_or_default().iter().any(|c| shows_something(&go_of(c), depth - 1)))
}

/// Controller connectivity of the screen: how many controls there are and the labels of those that no sequence of d-pad
/// moves reaches from the first one (a trap for a player without a touch screen).
pub fn reachability(vm: &mut Vm) -> (usize, Vec<String>) {
    let controls = collect(vm);
    if controls.is_empty() {
        return (0, vec![]);
    }
    let name = |f: &Focusable| format!("{}@{:.0},{:.0}", if f.label.is_empty() { f.kind } else { f.label.as_str() }, f.rect[0], f.rect[1]);
    let mut seen = vec![false; controls.len()];
    let mut queue = vec![0usize];
    seen[0] = true;
    while let Some(at) = queue.pop() {
        for dir in ['u', 'd', 'l', 'r'] {
            set_focus(vm, controls[at].go.clone(), Some(controls[at].rect));
            if let Some(next) = choose_control(vm, dir) {
                if let Some(i) = controls.iter().position(|f| same(&f.go, &next.go)) {
                    if !seen[i] {
                        seen[i] = true;
                        queue.push(i);
                    }
                }
            }
        }
    }
    clear(vm);
    let missing = controls.iter().zip(&seen).filter(|(_, s)| !**s).map(|(f, _)| name(f)).collect();
    (controls.len(), missing)
}

/// Every control of the screen, one line each: number, first one marked, kind, rectangle, where up / down / left / right lead
/// (-1: nowhere) and label. `tools/pad-moves.py` judges them.
pub fn moves(vm: &mut Vm) -> Vec<String> {
    let controls = collect(vm);
    let first = crate::console_mode::main_control(vm);
    let mut out = vec![];
    for (i, f) in controls.iter().enumerate() {
        let to = ['u', 'd', 'l', 'r'].map(|dir| {
            set_focus(vm, f.go.clone(), Some(f.rect));
            choose_control(vm, dir).and_then(|n| controls.iter().position(|c| same(&c.go, &n.go))).filter(|&n| n != i).map_or(-1, |n| n as i32)
        });
        let mark = if first.as_ref().is_some_and(|m| same(&m.go, &f.go)) { "*" } else { "-" };
        let name = with_go(&f.go, |g| g.name.clone()).unwrap_or_default();
        out.push(format!("{i}|{mark}|{}|{:.0},{:.0},{:.0},{:.0}|{},{},{},{}|{}|{name}", f.kind, f.rect[0], f.rect[1], f.rect[2], f.rect[3], to[0], to[1], to[2], to[3],
            f.label.replace(['\n', '|'], " ").chars().take(40).collect::<String>()));
    }
    clear(vm);
    out
}

/// Whether the control can be picked up and dropped (an item of the inventory, a loadout slot): it handles the drag itself. The
/// list a button lies in, a list and a slider take drags too, but there cross is a plain click.
pub(crate) fn draggable(vm: &mut Vm, go: &Value) -> bool {
    let list_or_slider = |c: &Value| with_comp(c, |c| c.enabled && matches!(&c.k, CK::ScrollRect { .. } | CK::Sel(_))) == Some(true);
    !with_go(go, |g| g.comps.iter().any(list_or_slider)).unwrap_or(true) && vm.has_handler(go, Ev::Drag)
}

/// Whether the focused control sits inside a scrollable list (the right stick then scrolls that list).
pub fn in_scroll_view(vm: &Vm) -> bool {
    !vm.eng.focus.is_null() && vm.eng.scrollrects.iter().any(|comp| {
        let go = go_of(comp);
        active_in_hierarchy(&go) && within(&vm.eng.focus, &go) && with_comp(comp, |c| c.enabled).unwrap_or(false)
    })
}

/// Recomputes the focused control's presented rectangle (after its part scrolled).
pub fn refresh_rect(vm: &mut Vm) {
    if !vm.eng.focus.is_null() {
        let go = vm.eng.focus.clone();
        select_control(vm, &go);
    }
}

/// Text of the focused control (logs and tests).
pub fn focused_label(vm: &Vm) -> Option<String> {
    (!vm.eng.focus.is_null()).then(|| text_under(&transform_of(&vm.eng.focus), 3))
}


fn choose_control(vm: &mut Vm, dir: char) -> Option<Focusable> {
    let from = current_rect(vm);
    let page_left = crate::console_mode::enabled(vm).then(|| vm.eng.desktop_layout.content_left());
    let find = |controls: &[Focusable], focus: &Value| {
        let next = match controls.iter().position(|f| same(&f.go, focus)) {
            Some(i) => neighbour(controls, &controls[i].rect, dir, page_left).unwrap_or(i),
            None => match (from, page_left) {
                // the selected control is there but takes no press any more (the button of the page shown): go on from it
                (Some(rect), Some(_)) if !focus.is_null() => neighbour(controls, &rect, dir, page_left)?,
                _ => (0..controls.len()).min_by(|&a, &b| {
                    let (ca, cb) = (center(&controls[a].rect), center(&controls[b].rect));
                    (ca.1, ca.0).partial_cmp(&(cb.1, cb.0)).unwrap()
                })?,
            },
        };
        controls.get(next).cloned()
    };
    if !vm.eng.cache_focus_controls {
        let controls = reachable(vm);
        return find(&controls, &vm.eng.focus);
    }
    let revision = (INPUT_EPOCH.load(Relaxed), LAYOUT_EPOCH.load(Relaxed), vm.eng.desktop_layout.width());
    if vm.eng.focus_cache.as_ref().is_none_or(|cache| cache.revision != revision) {
        let controls = reachable(vm);
        vm.eng.focus_cache = Some(ControlCache { revision, controls });
    }
    find(&vm.eng.focus_cache.as_ref()?.controls, &vm.eng.focus)
}

/// Interactive elements visible on screen and reachable (not hidden by another element).
pub fn collect(vm: &mut Vm) -> Vec<Focusable> {
    let mut controls = reachable(vm);
    for control in &mut controls {
        control.label = text_under(&transform_of(&control.go), 3);
    }
    controls
}

/// Active nodes whose rectangle contains the point (top-left space), in draw order: (path, components).
pub fn nodes_at(vm: &mut Vm, px: f32, py: f32) -> Vec<(String, Vec<Value>)> {
    fn walk(vm: &Vm, tr: &Value, x: Xf, vh: f32, p: (f32, f32), path: &str, out: &mut Vec<(String, Vec<Value>)>) {
        let go = go_of(tr);
        let Some((active, name, comps)) = with_go(&go, |g| (g.active && !g.port_hidden, g.name.clone(), g.comps.clone())) else { return };
        if !active {
            return;
        }
        let path = if path.is_empty() { name } else { format!("{path}/{name}") };
        let r = bbox(&x, vh);
        if p.0 >= r[0] && p.0 <= r[2] && p.1 >= r[1] && p.1 <= r[3] {
            out.push((path.clone(), comps));
        }
        for ch in with_tr(tr, |t| t.children.clone()).unwrap_or_default() {
            if let Some(cx) = view_child_xf(vm, &x, &ch) {
                walk(vm, &ch, cx, vh, p, &path, out);
            }
        }
    }
    let sh = vm.eng.screen.1 as f32;
    let mut roots: Vec<(i32, Value)> = vec![];
    for go in vm.eng.gos.clone() {
        let tr = with_go(&go, |g| g.transform.clone()).unwrap_or(Value::Null);
        if !with_tr(&tr, |t| t.parent.is_null()).unwrap_or(false) || !with_go(&go, |g| g.active).unwrap_or(false) {
            continue;
        }
        let mut s = None;
        for c in with_go(&go, |g| g.comps.clone()).unwrap_or_default() {
            with_comp(&c, |k| {
                if let CK::Canvas(cd) = &k.k {
                    s = Some(cd.sorting);
                }
            });
        }
        if let Some(s) = s {
            roots.push((s, tr));
        }
    }
    roots.sort_by_key(|r| r.0);
    let mut out = vec![];
    for (_, tr) in roots {
        let x = view_xf(vm, &tr);
        walk(vm, &tr, x, sh, (px, py), "", &mut out);
    }
    out
}

/// Non-empty texts of active nodes whose rectangle touches the screen (no occlusion test).
pub fn visible_texts(vm: &mut Vm) -> Vec<([f32; 4], String)> {
    fn walk(vm: &Vm, tr: &Value, x: Xf, vh: f32, sw: f32, out: &mut Vec<([f32; 4], String)>) {
        let go = go_of(tr);
        if !with_go(&go, |g| g.active && !g.port_hidden).unwrap_or(false) {
            return;
        }
        for c in with_go(&go, |g| g.comps.clone()).unwrap_or_default() {
            if let Some(t) = with_comp(&c, |k| if let CK::Text(t) = &k.k { k.enabled.then(|| t.text.clone()) } else { None }).flatten() {
                let r = bbox(&x, vh);
                let t: String = t.chars().filter(|c| *c == '\n' || !c.is_control()).collect();
                if !t.trim().is_empty() && r[2] > 0.0 && r[3] > 0.0 && r[0] < sw && r[1] < vh {
                    out.push((r, t));
                }
            }
        }
        for ch in with_tr(tr, |t| t.children.clone()).unwrap_or_default() {
            if let Some(cx) = view_child_xf(vm, &x, &ch) {
                walk(vm, &ch, cx, vh, sw, out);
            }
        }
    }
    let (sw, sh) = (vm.eng.desktop_layout.width(), vm.eng.screen.1 as f32);
    let mut out = vec![];
    for go in vm.eng.gos.clone() {
        let tr = with_go(&go, |g| g.transform.clone()).unwrap_or(Value::Null);
        if !with_tr(&tr, |t| t.parent.is_null()).unwrap_or(false) || !with_go(&go, |g| g.active).unwrap_or(false) {
            continue;
        }
        let x = view_xf(vm, &tr);
        walk(vm, &tr, x, sh, sw, &mut out);
    }
    out
}

fn center(r: &[f32; 4]) -> (f32, f32) {
    ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0)
}

fn gap(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 {
    if a1 < b0 {
        b0 - a1
    } else if b1 < a0 {
        a0 - b1
    } else {
        0.0
    }
}

/// The control a direction ('u','d','l','r') leads to, `None` if there is none: only what really lies that way (its near edge is
/// past the current control's far edge) counts. What faces the current control comes first; up and down take a control beside
/// that line when it is whole rows nearer, and never leave the page for the player column (`page_left`: where the page
/// starts, console mode). A control lying over another (a button inside a click zone) is compared by its centre.
pub fn neighbour(list: &[Focusable], cur: &[f32; 4], dir: char, page_left: Option<f32>) -> Option<usize> {
    let vertical = matches!(dir, 'u' | 'd');
    let (px, py) = center(cur);
    // best facing control, best other one, best one that lies more across than along the direction: (score, distance to its near edge, to its far edge, index)
    let mut best: [Option<(f32, f32, f32, usize)>; 3] = [None; 3];
    for (i, f) in list.iter().enumerate() {
        let r = &f.rect;
        let (cx, cy) = center(r);
        let (near, far, toward) = match dir {
            'u' => (cur[1] - r[3], cur[1] - r[1], py - cy),
            'd' => (r[1] - cur[3], r[3] - cur[3], cy - py),
            'l' => (cur[0] - r[2], cur[0] - r[0], px - cx),
            _ => (r[0] - cur[2], r[2] - cur[2], cx - px),
        };
        let over = r[0].max(cur[0]) + 3.0 < r[2].min(cur[2]) && r[1].max(cur[1]) + 3.0 < r[3].min(cur[3]);
        let leaves = vertical && page_left.is_some_and(|x| (cx < x) != (px < x));
        if toward < 2.0 || near < -4.0 && !over || leaves {
            continue;
        }
        let (side, off) = if vertical { (gap(cur[0], cur[2], r[0], r[2]), (cx - px).abs()) } else { (gap(cur[1], cur[3], r[1], r[3]), (cy - py).abs()) };
        // touching at a corner is not facing
        let side = if side == 0.0 && !over && (if vertical { cur[2].min(r[2]) - cur[0].max(r[0]) } else { cur[3].min(r[3]) - cur[1].max(r[1]) }) < 3.0 { 1.0 } else { side };
        let near = if over { toward } else { near.max(0.0) };
        // at the end of a row, left and right stay there rather than jump far up or down; only the player column is that far off
        let column = page_left.is_some_and(|x| (cx < x) != (px < x));
        if !vertical && !column && page_left.is_some() && side > near + 40.0 {
            continue;
        }
        let score = near + 3.0 * side + 0.25 * off;
        let slot = &mut best[if side == 0.0 { 0 } else if side <= near + 40.0 { 1 } else { 2 }];
        if slot.is_none_or(|b| score < b.0) {
            *slot = Some((score, near, far, i));
        }
    }
    match best {
        [Some(facing), Some(other), _] if vertical && other.2 < facing.1 => Some(other.3),
        [facing, other, across] => facing.or(other).or(across).map(|b| b.3),
    }
}

/// Applies navigation shared by the native hosts. The host owns click delivery.
pub fn pad_action(vm: &mut Vm, action: char, select_before_click: bool) -> (Option<(f32, f32)>, bool) {
    if vm.dropdown_navigate(action) {
        return (None, false);
    }
    let click = match action {
        'a' => {
            let at = activation_point(vm);
            if at.is_none() && select_before_click {
                navigate(vm, 'd');
                activation_point(vm)
            } else {
                at
            }
        }
        'b' => {
            if !vm.back_from_desktop_picker() {
                clear(vm);
            }
            None
        }
        'p' => menu_step(vm, -1),
        'n' => menu_step(vm, 1),
        'u' | 'd' | 'l' | 'r' => {
            let before = vm.eng.focus.clone();
            navigate(vm, action);
            return (None, !same(&before, &vm.eng.focus));
        }
        _ => None,
    };
    (click, false)
}

/// Moves the focus; without a valid focus, takes the first element in reading order.
pub fn navigate(vm: &mut Vm, dir: char) -> Option<Focusable> {
    let Some(mut f) = choose_control(vm, dir) else {
        // nothing lies that way: in console mode the selection stays
        if !crate::console_mode::enabled(vm) {
            clear(vm);
        }
        return None;
    };
    f.label = text_under(&transform_of(&f.go), 3);
    set_focus(vm, f.go.clone(), Some(f.rect));
    Some(f)
}

/// Point (y up, like `Engine::mouse`) where to click to activate the focused element.
pub fn activation_point(vm: &mut Vm) -> Option<(f32, f32)> {
    if current_rect(vm).is_none() {
        let default = crate::save_slots::home_default(vm)?;
        select_control(vm, &default);
    }
    let at = pointer(vm)?;
    let go = vm.eng.focus.clone();
    if kind_of(vm, &go).is_none() {
        return None;
    }
    let hit = raycast(vm, [at.0, at.1]);
    (!hit.is_null() && (within(&hit, &go) || within(&go, &hit))).then_some(at)
}

/// The selection cannot be pressed any more: gone, or something was drawn over it.
pub(crate) fn lost(vm: &mut Vm) -> bool {
    let go = vm.eng.focus.clone();
    let Some((x, y)) = pointer(vm) else { return true };
    let hit = raycast(vm, [x, y]);
    !within(&hit, &go) && !within(&go, &hit) || crate::console_mode::enabled(vm) && !shows_something(&go, 3)
}

/// The control nearest to a place.
pub(crate) fn nearest(list: &[Focusable], rect: &[f32; 4]) -> Option<Focusable> {
    let (x, y) = center(rect);
    let far = |f: &Focusable| { let (a, b) = center(&f.rect); (a - x).hypot(b - y) };
    list.iter().min_by(|a, b| far(a).total_cmp(&far(b))).cloned()
}

/// Selects the control and tells whether a press on it reaches it, and not something drawn over it (tests).
pub fn press_lands(vm: &mut Vm, go: &Value) -> bool {
    select_control(vm, go);
    let Some(at) = activation_point(vm) else { return false };
    let hit = raycast(vm, [at.0, at.1]);
    let click = vm.find_ev_handler(&hit, Ev::Click);
    let down = vm.find_ev_handler(&hit, Ev::Down);
    within(&hit, go) || same(&click, go) || same(&down, go)
}

pub fn pointer(vm: &Vm) -> Option<(f32, f32)> {
    let (x, y) = center(&current_rect(vm)?);
    Some((x, vm.eng.screen.1 as f32 - y))
}

pub(crate) fn select_control(vm: &mut Vm, go: &Value) {
    let position = view_xf(vm, &transform_of(go));
    let rect = visible_rect(vm, bbox(&position, vm.eng.screen.1 as f32));
    set_focus(vm, go.clone(), rect);
}

fn set_focus(vm: &mut Vm, go: Value, rect: Option<[f32; 4]>) {
    if !same(&vm.eng.focus, &go) {
        mark_sel_dirty(&vm.eng.focus);
        mark_visual(&vm.eng.focus);
        mark_sel_dirty(&go);
        mark_visual(&go);
    }
    vm.eng.focus = go;
    vm.eng.focus_rect = rect;
}

pub fn clear(vm: &mut Vm) {
    set_focus(vm, Value::Null, None);
}

/// Scroll the focused list, or the closest visible viewport on the current screen.
pub fn scroll(vm: &mut Vm, dx: f32, dy: f32) {
    if vm.dropdown_scroll(-dy.signum()) {
        return;
    }
    let sh = vm.eng.screen.1 as f32;
    let at = pointer(vm);
    let mut lists = Vec::new();
    for comp in &vm.eng.scrollrects {
        let go = go_of(comp);
        if with_go(&go, |g| g.port_hidden).unwrap_or(true) || !active_in_hierarchy(&go) {
            continue;
        }
        let Some(viewport) = with_comp(comp, |c| match &c.k {
            CK::ScrollRect { viewport, content, horizontal, vertical, .. }
                if c.enabled && !content.is_null() &&
                    (dx != 0.0 && *horizontal || dy != 0.0 && *vertical) =>
                Some(if viewport.is_null() { transform_of(&go) } else { viewport.clone() }),
            _ => None,
        }).flatten() else { continue };
        let Some(rect) = visible_rect(vm, bbox(&view_xf(vm, &viewport), sh)) else { continue };
        let p = at.map_or_else(|| center(&rect), |(x, y)| {
            (x.clamp(rect[0] + 0.5, rect[2] - 0.5), (sh - y).clamp(rect[1] + 0.5, rect[3] - 0.5))
        });
        let owned = within(&vm.eng.focus, &go);
        let distance = at.map_or(0.0, |(x, y)| (x - p.0).hypot(sh - y - p.1));
        lists.push((comp.clone(), go, viewport, [p.0, sh - p.1], owned, distance));
    }
    lists.sort_by(|a, b| b.4.cmp(&a.4).then_with(|| a.5.total_cmp(&b.5)));
    let points: Vec<_> = lists.iter().map(|list| list.3).collect();
    let hits = raycast_points(vm, &canvas_roots(vm), &points);
    for ((comp, go, viewport, _, _, _), hit) in lists.into_iter().zip(hits) {
        if !within(&hit, &go) && !within(&hit, &go_of(&viewport)) {
            continue;
        }
        let logical = xf(vm, &viewport);
        let presented = view_xf(vm, &viewport);
        vm.scroll_by(&comp, dx * logical.scale[0] / presented.scale[0].abs().max(1e-6),
            dy * logical.scale[1] / presented.scale[1].abs().max(1e-6));
        return;
    }
}

/// Visible buttons that change menu (`swapMenu`), sorted top to bottom: the game's menu column.
pub fn menu_buttons(vm: &mut Vm) -> Vec<Focusable> {
    let mut v: Vec<Focusable> = collect(vm)
        .into_iter()
        .filter(|f| {
            with_go(&f.go, |g| g.comps.clone()).unwrap_or_default().iter().any(|c| {
                with_comp(c, |k| match &k.k {
                    CK::Sel(s) if s.kind == SelKind::Button => with_comp(&s.on_click, |e| matches!(&e.k, CK::Event(ev) if ev.persistent.iter().any(|p| p.method == "swapMenu"))).unwrap_or(false),
                    _ => false,
                })
                .unwrap_or(false)
            })
        })
        .collect();
    v.sort_by(|a, b| (a.rect[1], a.rect[0]).partial_cmp(&(b.rect[1], b.rect[0])).unwrap());
    v
}

/// Previous / next menu (`delta` = -1 / +1): moves the focus to the neighbouring menu button and returns its click point.
pub fn menu_step(vm: &mut Vm, delta: i32) -> Option<(f32, f32)> {
    let list = menu_buttons(vm);
    if list.is_empty() {
        return None;
    }
    let cur = list.iter().position(|f| same(&f.go, &vm.eng.focus)).unwrap_or(vm.eng.menu_idx.min(list.len() - 1));
    let n = list.len() as i32;
    let next = (((cur as i32 + delta) % n) + n) % n;
    vm.eng.menu_idx = next as usize;
    let f = &list[next as usize];
    set_focus(vm, f.go.clone(), Some(f.rect));
    let (cx, cy) = center(&f.rect);
    Some((cx, vm.eng.screen.1 as f32 - cy))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_direction_leads_to_what_lies_that_way() {
        let list = |rects: &[[f32; 4]]| rects.iter().map(|r| Focusable { go: Value::Null, rect: *r, label: String::new(), kind: "button" }).collect::<Vec<_>>();
        // a button on the right, a little lower: right reaches it, down goes to the button below even though it is further
        let page = list(&[[200.0, 100.0, 260.0, 130.0], [265.0, 104.0, 325.0, 134.0], [200.0, 180.0, 260.0, 210.0]]);
        let to = |i: usize, d| neighbour(&page, &page[i].rect, d, None);
        assert_eq!([to(0, 'r'), to(0, 'd'), to(0, 'u'), to(0, 'l')], [Some(1), Some(2), None, None]);
        assert_eq!([to(1, 'l'), to(2, 'u')], [Some(0), Some(0)]);
        // up and down stay on the page, left may go to the player column
        let page = list(&[[10.0, 300.0, 150.0, 330.0], [200.0, 100.0, 260.0, 130.0]]);
        assert_eq!(neighbour(&page, &page[1].rect, 'd', Some(170.0)), None);
        assert_eq!(neighbour(&page, &page[1].rect, 'l', Some(170.0)), Some(0));
        // up and down: the next row wins over a control straight below it but further
        let page = list(&[[200.0, 100.0, 260.0, 130.0], [270.0, 140.0, 330.0, 170.0], [200.0, 300.0, 260.0, 330.0]]);
        assert_eq!(neighbour(&page, &page[0].rect, 'd', None), Some(1));
        // the end of a row: a control far below on the right is not "right"
        let page = list(&[[200.0, 100.0, 260.0, 130.0], [265.0, 300.0, 325.0, 330.0]]);
        assert_eq!([neighbour(&page, &page[0].rect, 'r', Some(170.0)), neighbour(&page, &page[0].rect, 'd', Some(170.0))], [None, Some(1)]);
    }

    #[test]
    #[ignore = "requires prepared assets and a late-game save"]
    fn parked_canvas_pruning_preserves_focus_and_hit_targets() {
        let dll = std::env::var("NGU_TEST_DLL").unwrap();
        let assets = std::env::var("NGU_TEST_ASSETS").unwrap();
        let save = std::env::var("NGU_TEST_SAVE").unwrap();
        let mut vm = Vm::new(&dll);
        vm.eng.screen = (960, 600);
        vm.eng.desktop_panels = true;
        vm.load_scene(&assets).unwrap();
        vm.awake_all();
        crate::script::run_steps(&mut vm, &[
            "w,40".into(), "click,Start New Game".into(), "click,PLAY".into(),
            format!("l,{save}"), "w,45".into(), "call,HoverTooltip.offForever".into(),
            "call,HoverTooltip.hideTutorialTooltip".into(),
        ]);
        vm.eng.desktop_layout.set_width(960.0 / (544.0 / 600.0));
        let mut renderer = crate::render::Renderer::new(0, 0);
        let menus = crate::dev::menu_roots(&vm);
        let menu_field = crate::vm::field_ref(&vm, "MenuSwapper", "menuID").unwrap();
        let swapper = vm.eng.user_comps.iter().find(|c| {
            matches!(c, Value::Obj(object) if object.ty == menu_field.0)
        }).unwrap().clone();
        let mut checked = 0;
        for (menu, node) in menus.iter().enumerate() {
            if !with_go(node, |go| !go.port_hidden).unwrap_or(false) {
                continue;
            }
            crate::script::run_steps(&mut vm, &[format!("menu,{menu}")]);
            let active = crate::vm::read_field(&swapper, menu_field).unwrap();
            assert_eq!(active.as_i32(), menu as i32);
            renderer.prepare_layout(&mut vm);
            vm.eng.parked_menu_canvases.clear();
            vm.eng.cache_focus_controls = false;
            let reference = collect(&mut vm);

            crate::ui::cache_menu_canvases(&mut vm);
            assert!(!vm.eng.parked_menu_canvases.is_empty());
            let controls = collect(&mut vm);
            assert_eq!(controls.len(), reference.len());
            for (actual, expected) in controls.iter().zip(&reference) {
                assert!(same(&actual.go, &expected.go));
                assert_eq!(actual.rect, expected.rect);
            }
            checked += 1;
            if controls.is_empty() {
                continue;
            }
            let run = |vm: &mut Vm, cached| {
                clear(vm);
                vm.eng.cache_focus_controls = cached;
                vm.eng.focus_cache = None;
                ['d', 'r', 'r', 'l'].map(|direction| navigate(vm, direction).unwrap().rect)
            };
            assert_eq!(run(&mut vm, false), run(&mut vm, true));
        }
        assert!(checked >= 50, "only checked {checked} screens");
        println!("Checked focus hit targets in {checked} menus");
    }
}
