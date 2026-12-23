//! Console mode's shorter pages (maintainer, 29 Nov 2026): the paged grids show fewer rows a page and get more pages,
//! so nothing scrolls. The game's own paging still does the work: the page size its `changePage` multiplies by is read
//! at run time (`Op::PageSize`), the lists of cells it pages over are shortened, the cells left out are hidden, and the
//! missing page buttons are copies of the last one. Everything is put back when the mode goes off.
use crate::unity::*;
use crate::value::*;
use crate::Vm;

/// The page size written in the game's `changePage` methods.
pub const GAME_PAGE: i32 = 108;

/// Controllers whose `changePage` / `currentPages` multiply by `GAME_PAGE` (index = page size slot).
const PAGED: [&str; 4] = ["AllAchievementsController", "AllItemListController", "ItopodPerkController", "BeastQuestPerkController"];

/// Rows of twelve cells a page on the grids of 9 rows (7 instead of 9), and the achievements' 13 x 7.
const ROWS: usize = 7;
const ACHIEVEMENT_COLUMNS: usize = 13;
/// The wishes show two rows of seven (the game shows three), the bestiary three rows of twelve (four).
const WISH_PODS: usize = 14;
const BESTIARY_ICONS: usize = 36;

pub fn page_kind(owner: &str, method: &str) -> Option<u8> {
    let k = PAGED.iter().position(|t| *t == owner)?;
    matches!(method, "changePage" | "currentPages").then_some(k as u8)
}

pub fn page_size(vm: &Vm, k: u8) -> i32 {
    match vm.eng.page_size[k as usize] {
        0 => GAME_PAGE,
        n => n,
    }
}

/// What was changed, to put it back.
#[derive(Default)]
pub struct Repage {
    done: u32,
    lists: Vec<(Value, Vec<Value>)>,
    hidden: Vec<Value>,
    added: Vec<Value>,
    /// graphics and buttons of the added buttons, each with the one it was copied from
    twins: Vec<(Value, Value)>,
    labels: Vec<(Value, String)>,
    moved: Vec<(Value, [f32; 2], [f32; 2])>,
}

fn controller(vm: &Vm, ty: &str) -> Option<Value> {
    vm.eng.user_comps.iter().find(|c| matches!(c, Value::Obj(o) if vm.types[o.ty as usize].name == ty)).cloned()
}

fn field(vm: &Vm, obj: &Value, name: &str) -> Value {
    let Value::Obj(o) = obj else { return Value::Null };
    match vm.types[o.ty as usize].fields.iter().position(|n| n == name) {
        Some(s) => o.f.borrow()[s].clone(),
        None => Value::Null,
    }
}

/// The objects a controller of the game keeps in one of its lists.
pub(crate) fn listed(vm: &Vm, controller_type: &str, name: &str) -> Vec<Value> {
    controller(vm, controller_type).map(|c| items(&field(vm, &c, name))).unwrap_or_default()
}

fn set_field(vm: &Vm, obj: &Value, name: &str, v: Value) {
    if let Value::Obj(o) = obj {
        if let Some(s) = vm.types[o.ty as usize].fields.iter().position(|n| n == name) {
            o.f.borrow_mut()[s] = v;
        }
    }
}

fn items(list: &Value) -> Vec<Value> {
    match list {
        Value::Obj(o) => match &*o.x.borrow() {
            Ext::List(l) | Ext::Arr(l) => l.clone(),
            _ => vec![],
        },
        _ => vec![],
    }
}

fn set_items(list: &Value, v: Vec<Value>) {
    if let Value::Obj(o) = list {
        if let Ext::List(l) | Ext::Arr(l) = &mut *o.x.borrow_mut() {
            *l = v;
        }
    }
}

fn call(vm: &mut Vm, obj: &Value, method: &str, args: Vec<Value>) {
    let Value::Obj(o) = obj else { return };
    if let Some(mid) = vm.find_method(o.ty, method, args.len() + 1) {
        let mut a = vec![obj.clone()];
        a.extend(args);
        if let Err(e) = vm.invoke(mid, a) {
            crate::elog!("[repage] {method}: {}", crate::dev::show(vm, &e));
        }
    }
}

/// The cell of a grid a component sits in (its ancestor right under the grid).
fn cell_of(comp: &Value) -> Value {
    let mut go = go_of(comp);
    loop {
        let parent = with_tr(&transform_of(&go), |t| t.parent.clone()).unwrap_or_default();
        let parent_go = go_of(&parent);
        let grid = with_go(&parent_go, |g| g.name == "Slots" || g.name == "Bestiary Grid").unwrap_or(true);
        if grid || matches!(parent, Value::Null) {
            return go;
        }
        go = parent_go;
    }
}

/// Among the controls of a page of the game, the button that turns to the next page (or the one before): `None` at the last
/// (first) one, or when there are no pages.
pub(crate) fn turn(vm: &Vm, controls: &[crate::focus::Focusable], forward: bool) -> Option<Value> {
    let calls: Vec<(String, Value, i32, Value)> = controls.iter().filter_map(|f| {
        with_go(&f.go, |g| g.comps.clone())?.iter().find_map(|c| {
            let click = with_comp(c, |c| match &c.k { CK::Sel(s) => Some(s.on_click.clone()), _ => None }).flatten()?;
            with_comp(&click, |c| match &c.k {
                CK::Event(ev) => ev.persistent.iter().find(|p| matches!(p.method.as_str(), "changePage" | "pageUp" | "pageDown")).map(|p| (p.method.clone(), p.target.clone(), p.arg_i)),
                _ => None,
            }).flatten()
        }).map(|(method, target, page)| (method, target, page, f.go.clone()))
    }).collect();
    let Some(ctrl) = calls.iter().find(|c| c.0 == "changePage").map(|c| c.1.clone()) else {
        // the bestiary: `pageUp` is the page after
        let wanted = if forward { "pageUp" } else { "pageDown" };
        return calls.into_iter().find(|c| c.0 == wanted).map(|c| c.3);
    };
    let int = |v: Value| if let Value::I32(n) = v { Some(n) } else { None };
    // the item list, the quirks and the wishes only know what their first cell shows
    let first = |list: &str| int(field(vm, items(&field(vm, &ctrl, list)).first()?, "id"));
    let shown = |list: &str, size: i32| {
        let id = first(list)?;
        let at = items(&field(vm, &ctrl, "curValidUpgradesList")).iter().position(|v| int(v.clone()) == Some(id))?;
        Some(at as i32 / size.max(1))
    };
    let now = first("itemList").map(|id| (id - 1) / page_size(vm, 1))
        .or_else(|| shown("quirkControllers", page_size(vm, 3)))
        .or_else(|| shown("pods", items(&field(vm, &ctrl, "pods")).len() as i32))
        .or_else(|| ["curPage", "page"].iter().find_map(|name| int(field(vm, &ctrl, name))))?;
    let wanted = now + if forward { 1 } else { -1 };
    calls.into_iter().find(|c| c.0 == "changePage" && c.2 == wanted).map(|c| c.3)
}

/// Page buttons of a controller: buttons whose click calls its `changePage(n)`, by page.
fn page_buttons(vm: &Vm, ctrl: &Value) -> Vec<(i32, Value)> {
    let ctrl_go = go_of(ctrl);
    let mut out = vec![];
    for go in &vm.eng.gos {
        // (copies left from an earlier time in console mode are inactive)
        let Some(comps) = with_go(go, |g| g.active.then(|| g.comps.clone())).flatten() else { continue };
        for c in comps {
            let click = with_comp(&c, |c| match &c.k {
                CK::Sel(s) => Some(s.on_click.clone()),
                _ => None,
            }).flatten();
            let Some(click) = click else { continue };
            let page = with_comp(&click, |c| match &c.k {
                CK::Event(ev) => ev.persistent.iter().find(|p| p.method == "changePage" && (same(&p.target, ctrl) || same(&go_of(&p.target), &ctrl_go))).map(|p| p.arg_i),
                _ => None,
            }).flatten();
            if let Some(n) = page {
                out.push((n, go.clone()));
            }
        }
    }
    out.sort_by_key(|(n, _)| *n);
    out.dedup_by_key(|(n, _)| *n);
    out
}

fn text_comp(go: &Value) -> Option<Value> {
    let tr = transform_of(go);
    let kids = with_tr(&tr, |t| t.children.clone()).unwrap_or_default();
    std::iter::once(go.clone()).chain(kids.iter().map(go_of)).find_map(|g| {
        with_go(&g, |g| g.comps.iter().find(|c| with_comp(c, |c| matches!(c.k, CK::Text(_))).unwrap_or(false)).cloned()).flatten()
    })
}

impl Repage {
    fn hide(&mut self, go: &Value) {
        if !with_go(go, |g| g.port_hidden).unwrap_or(true) {
            crate::console_mode::set_hidden(go, true);
            self.hidden.push(go.clone());
        }
    }

    fn relabel(&mut self, go: &Value, label: &str) {
        let Some(t) = text_comp(go) else { return };
        let old = with_comp(&t, |c| match &mut c.k {
            CK::Text(d) => {
                let old = std::mem::replace(&mut d.text, label.to_string());
                d.layout = None;
                Some(old)
            }
            _ => None,
        }).flatten();
        if let Some(old) = old {
            mark_dirty(&go_of(&t));
            if !self.added.iter().any(|a| same(a, go)) {
                self.labels.push((t, old));
            }
        }
    }

    fn move_to(&mut self, go: &Value, apos: [f32; 2], size: [f32; 2]) {
        let tr = transform_of(go);
        if let Some((a, s)) = with_tr(&tr, |t| (std::mem::replace(&mut t.apos, apos), std::mem::replace(&mut t.size, size))) {
            if !self.added.iter().any(|x| same(x, go)) {
                self.moved.push((tr, a, s));
            }
            mark_dirty(go);
            bump_layout(go);
        }
    }

    /// Hides the cells of `list` from `keep` on (they still get the game's ids, nobody sees them).
    fn hide_from(&mut self, vm: &Vm, ctrl: &Value, list: &str, keep: usize) {
        for c in items(&field(vm, ctrl, list)).iter().skip(keep) {
            if !matches!(c, Value::Null) {
                let cell = cell_of(c);
                self.hide(&cell);
            }
        }
    }

    /// Shortens a list the game pages over (its length is the page size).
    fn shorten(&mut self, vm: &Vm, ctrl: &Value, list: &str, keep: usize) {
        let l = field(vm, ctrl, list);
        let all = items(&l);
        if all.len() > keep {
            set_items(&l, all[..keep].to_vec());
            self.lists.push((l, all));
        }
    }

    /// Adds copies of the last page button until there are `pages` (each calls `changePage` with its own page).
    fn add_buttons(&mut self, vm: &mut Vm, buttons: &mut Vec<(i32, Value)>, pages: usize) {
        let Some((last_n, last)) = buttons.last().cloned() else { return };
        let step = match buttons.len() {
            n if n >= 2 => {
                let a = with_tr(&transform_of(&buttons[n - 2].1), |t| t.apos).unwrap_or_default();
                let b = with_tr(&transform_of(&last), |t| t.apos).unwrap_or_default();
                [b[0] - a[0], b[1] - a[1]]
            }
            _ => [with_tr(&transform_of(&last), |t| t.size[0] + 10.0).unwrap_or(80.0), 0.0],
        };
        let at = with_tr(&transform_of(&last), |t| t.apos).unwrap_or_default();
        for k in buttons.len()..pages {
            let Some(copy) = clone_go(vm, &last) else { return };
            let (mut from, mut to) = (vec![], vec![]);
            collect(&last, &mut from);
            collect(&copy, &mut to);
            let comps = |all: &[Value]| all.iter().flat_map(|go| with_go(go, |g| g.comps.clone()).unwrap_or_default()).collect::<Vec<_>>();
            self.twins.extend(comps(&from).into_iter().zip(comps(&to)));
            let page = k as i32;
            let steps = (page - last_n) as f32;
            with_tr(&transform_of(&copy), |t| t.apos = [at[0] + step[0] * steps, at[1] + step[1] * steps]);
            set_page_arg(&copy, page);
            self.added.push(copy.clone());
            buttons.push((page, copy));
        }
    }

    /// The added buttons take the look the game's theme gave to the buttons they were copied from, maybe since the copy.
    pub fn restyle(&self) {
        for (from, to) in &self.twins {
            let changed = with_comp(from, |a| with_comp(to, |b| match (&a.k, &mut b.k) {
                (CK::Sel(a), CK::Sel(b)) if a.colors != b.colors => { b.colors = a.colors; true }
                (CK::Image(a), CK::Image(b)) if a.color != b.color || !same(&a.sprite, &b.sprite) => { *b = a.clone(); true }
                (CK::Text(a), CK::Text(b)) if a.color != b.color => { b.color = a.color; true }
                _ => false,
            })).flatten().unwrap_or(false);
            if changed { mark_dirty(&go_of(to)); }
        }
    }

    pub fn apply(&mut self, vm: &mut Vm) {
        if self.done == 0x3f {
            return;
        }
        // Achievements: 13 x 7 a page (the cells are placed by the console layout)
        if self.done & 1 == 0 {
            if let Some(c) = controller(vm, PAGED[0]) {
                self.done |= 1;
                let size = ACHIEVEMENT_COLUMNS * ROWS;
                vm.eng.page_size[0] = size as i32;
                // the first page's cells already hold ids 0.. (the game draws them when the menu opens)
                self.hide_from(vm, &c, "achievementsList", size);
            }
        }
        // Item List: 12 x 7 a page, page buttons named after their ranges as the game does
        if self.done & 2 == 0 {
            if let Some(c) = controller(vm, PAGED[1]) {
                self.done |= 2;
                let size = 12 * ROWS;
                vm.eng.page_size[1] = size as i32;
                self.hide_from(vm, &c, "itemList", size);
                let mut buttons = page_buttons(vm, &c);
                let last = buttons.len() * GAME_PAGE as usize;
                self.add_buttons(vm, &mut buttons, last.div_ceil(size));
                for (n, b) in &buttons {
                    let first = *n as usize * size + 1;
                    self.relabel(b, &format!("{}-{}", first, first + size - 1));
                }
                call(vm, &c, "changePage", vec![Value::I32(0)]);
            }
        }
        // ITOPOD perks and quirks: 12 x 7 a page
        for (k, list) in [(2usize, "perkControllers"), (3, "quirkControllers")] {
            if self.done & (1 << k) != 0 {
                continue;
            }
            let Some(c) = controller(vm, PAGED[k]) else { continue };
            self.done |= 1 << k;
            let size = 12 * ROWS;
            vm.eng.page_size[k] = size as i32;
            self.hide_from(vm, &c, list, size);
            let total = items(&field(vm, &c, "maxLevel")).len();
            let mut buttons = page_buttons(vm, &c);
            self.add_buttons(vm, &mut buttons, total.div_ceil(size));
            for (n, b) in &buttons {
                self.relabel(b, &format!("Page {}", n + 1));
            }
            set_field(vm, &c, "page", Value::I32(0));
            call(vm, &c, "changePage", vec![Value::I32(0)]);
        }
        // Wishes: two rows of seven, numbered page buttons (as many as needed)
        if self.done & 16 == 0 {
            if let Some(c) = controller(vm, "WishesController") {
                self.done |= 16;
                self.hide_from(vm, &c, "pods", WISH_PODS);
                self.shorten(vm, &c, "pods", WISH_PODS);
                let wishes = items(&field(vm, &field(vm, &field(vm, &c, "character"), "wishes"), "wishes")).len();
                let pages = wishes.div_ceil(WISH_PODS);
                let list = field(vm, &c, "pageButtons");
                let originals: Vec<Value> = items(&list).iter().map(go_of).collect();
                let mut buttons: Vec<(i32, Value)> = originals.iter().enumerate().map(|(i, b)| (i as i32, b.clone())).collect();
                self.add_buttons(vm, &mut buttons, pages);
                // one row of narrow buttons over the original row's width
                let (a0, s0) = with_tr(&transform_of(&originals[0]), |t| (t.apos, t.size)).unwrap_or_default();
                let an = with_tr(&transform_of(&originals[originals.len() - 1]), |t| t.apos).unwrap_or_default();
                let step = (an[0] - a0[0] + s0[0]) / buttons.len().max(1) as f32;
                let w = (step * 0.8).min(s0[0]);
                for (n, b) in &buttons {
                    self.relabel(b, &format!("{}", n + 1));
                    self.move_to(b, [a0[0] - s0[0] / 2.0 + w / 2.0 + *n as f32 * step, a0[1]], [w, s0[1]]);
                }
                // the game's list of page buttons gets the copies' Button components
                let mut all = items(&list);
                let before = all.clone();
                for (_, b) in buttons.iter().skip(originals.len()) {
                    if let Some(button) = with_go(b, |g| g.comps.iter().find(|c| with_comp(c, |c| matches!(c.k, CK::Sel(_))).unwrap_or(false)).cloned()).flatten() {
                        all.push(button);
                    }
                }
                if all.len() > before.len() {
                    set_items(&list, all);
                    self.lists.push((list, before));
                }
                call(vm, &c, "updatePageButtons", vec![]);
                call(vm, &c, "changePage", vec![Value::I32(0)]);
            }
        }
        // Bestiary: three rows of twelve
        if self.done & 32 == 0 {
            if let Some(c) = controller(vm, "BestiaryController") {
                self.done |= 32;
                self.hide_from(vm, &c, "bestiaryIcons", BESTIARY_ICONS);
                self.shorten(vm, &c, "bestiaryIcons", BESTIARY_ICONS);
                refresh_bestiary(vm, &c);
            }
        }
    }

    pub fn release(&mut self, vm: &mut Vm) {
        vm.eng.page_size = [0; 4];
        for (l, v) in self.lists.drain(..) {
            set_items(&l, v);
        }
        for go in self.hidden.drain(..) {
            crate::console_mode::set_hidden(&go, false);
        }
        self.twins.clear();
        for go in self.added.drain(..) {
            with_go(&go, |g| g.active = false);
            crate::console_mode::set_hidden(&go, true);
            bump_hierarchy();
        }
        for (t, old) in self.labels.drain(..) {
            with_comp(&t, |c| if let CK::Text(d) = &mut c.k { d.text = old; d.layout = None; });
            mark_dirty(&go_of(&t));
        }
        for (tr, a, s) in self.moved.drain(..) {
            with_tr(&tr, |t| { t.apos = a; t.size = s; });
            mark_dirty(&go_of(&tr));
            bump_layout(&go_of(&tr));
        }
        if self.done & 1 != 0 { if let Some(c) = controller(vm, PAGED[0]) { call(vm, &c, "changePage", vec![Value::I32(0)]); } }
        if self.done & 2 != 0 { if let Some(c) = controller(vm, PAGED[1]) { call(vm, &c, "changePage", vec![Value::I32(0)]); } }
        for k in [2usize, 3] {
            if self.done & (1 << k) != 0 {
                if let Some(c) = controller(vm, PAGED[k]) {
                    set_field(vm, &c, "page", Value::I32(0));
                    call(vm, &c, "changePage", vec![Value::I32(0)]);
                }
            }
        }
        if self.done & 16 != 0 {
            if let Some(c) = controller(vm, "WishesController") {
                call(vm, &c, "updatePageButtons", vec![]);
                call(vm, &c, "changePage", vec![Value::I32(0)]);
            }
        }
        if self.done & 32 != 0 {
            if let Some(c) = controller(vm, "BestiaryController") {
                refresh_bestiary(vm, &c);
            }
        }
        self.done = 0;
        vm.eng.layout_gos = None;
        invalidate_input();
    }
}

/// The bestiary's first page again, with its icons and caption counted from the current list.
fn refresh_bestiary(vm: &mut Vm, c: &Value) {
    set_field(vm, c, "pageID", Value::I32(-1));
    call(vm, c, "setPage", vec![Value::I32(0)]);
    call(vm, c, "updatePageText", vec![]);
}

fn set_page_arg(button: &Value, page: i32) {
    let comps = with_go(button, |g| g.comps.clone()).unwrap_or_default();
    for c in comps {
        let click = with_comp(&c, |c| match &c.k { CK::Sel(s) => Some(s.on_click.clone()), _ => None }).flatten();
        if let Some(click) = click {
            with_comp(&click, |c| if let CK::Event(ev) = &mut c.k {
                for p in ev.persistent.iter_mut().filter(|p| p.method == "changePage") {
                    p.arg_i = page;
                }
            });
        }
    }
}

/// A copy of a game object and its children, next to it under the same parent (engine components only: scripts are
/// left out). Its button gets its own click event.
fn clone_go(vm: &mut Vm, go: &Value) -> Option<Value> {
    let parent = with_tr(&transform_of(go), |t| t.parent.clone())?;
    let copy = copy_tree(go, &parent)?;
    with_tr(&parent, |t| t.children.push(transform_of(&copy)));
    let mut all = vec![];
    collect(&copy, &mut all);
    vm.eng.gos.extend(all);
    vm.eng.layout_gos = None;
    bump_hierarchy();
    invalidate_input();
    mark_dirty(&go_of(&parent));
    bump_layout(&copy);
    Some(copy)
}

fn collect(go: &Value, out: &mut Vec<Value>) {
    out.push(go.clone());
    for ch in with_tr(&transform_of(go), |t| t.children.clone()).unwrap_or_default() {
        collect(&go_of(&ch), out);
    }
}

fn native(ty: u32, x: Box<dyn std::any::Any>) -> Value {
    Value::Obj(Obj::new(ty, 0, Ext::Native(x)))
}

fn copy_tree(go: &Value, parent_tr: &Value) -> Option<Value> {
    let Value::Obj(src) = go else { return None };
    let (name, active, layer, tag, comps, tr) = with_go(go, |g| (g.name.clone(), g.active, g.layer, g.tag.clone(), g.comps.clone(), g.transform.clone()))?;
    let new_go = native(src.ty, Box::new(GoData {
        name, active, port_hidden: false, layer, tag, comps: vec![], transform: Value::Null, destroyed: false, dirty: true, cache: None, in_layout: false, hier: (0, false),
    }));
    let mut new_comps = vec![];
    let mut graphics: Vec<(Value, Value)> = vec![];
    let mut new_tr = Value::Null;
    for c in &comps {
        let Value::Obj(co) = c else { continue };
        let k = with_comp(c, |c| match &c.k {
            CK::Transform(t) => Some(CK::Transform(Box::new(Tr { parent: parent_tr.clone(), children: vec![], ..(**t).clone() }))),
            CK::Image(d) => Some(CK::Image(d.clone())),
            CK::RawImage(d) => Some(CK::RawImage(d.clone())),
            CK::Text(d) => Some(CK::Text(Box::new(TextD { layout: None, ..(**d).clone() }))),
            CK::Canvas(d) => Some(CK::Canvas(d.clone())),
            CK::Sel(d) => Some(CK::Sel(d.clone())),
            CK::Layout { kind, d } => Some(CK::Layout { kind: kind.clone(), d: d.clone() }),
            CK::Outline { color, dist } => Some(CK::Outline { color: *color, dist: *dist }),
            CK::Other(s) => Some(CK::Other(s.clone())),
            _ => None,
        }).flatten();
        let Some(k) = k else { continue };
        let enabled = with_comp(c, |c| c.enabled).unwrap_or(true);
        let nc = native(co.ty, Box::new(Comp { go: new_go.clone(), enabled, awoken: true, started: true, k }));
        if with_comp(&nc, |c| matches!(c.k, CK::Transform(_))).unwrap_or(false) {
            new_tr = nc.clone();
        }
        graphics.push((c.clone(), nc.clone()));
        new_comps.push(nc);
    }
    // a button's target graphic is its own copied image; its click event is its own
    for nc in &new_comps {
        let (target, click) = with_comp(nc, |c| match &c.k {
            CK::Sel(s) => (Some(s.target_graphic.clone()), Some(s.on_click.clone())),
            _ => (None, None),
        }).unwrap_or((None, None));
        let target = target.and_then(|t| graphics.iter().find(|(o, _)| same(o, &t)).map(|(_, n)| n.clone()));
        let click = click.and_then(|e| {
            let Value::Obj(eo) = &e else { return None };
            let ev = with_comp(&e, |c| match &c.k {
                CK::Event(ev) => Some(UEvent { persistent: ev.persistent.clone(), runtime: vec![] }),
                _ => None,
            }).flatten()?;
            Some(native(eo.ty, Box::new(Comp { go: Value::Null, enabled: true, awoken: true, started: true, k: CK::Event(ev) })))
        });
        with_comp(nc, |c| if let CK::Sel(s) = &mut c.k {
            if let Some(t) = target { s.target_graphic = t; }
            if let Some(e) = click { s.on_click = e; }
        });
    }
    let kids = with_tr(&tr, |t| t.children.clone()).unwrap_or_default();
    with_go(&new_go, |g| { g.comps = new_comps; g.transform = new_tr.clone(); });
    for ch in kids {
        if let Some(k) = copy_tree(&go_of(&ch), &new_tr) {
            let kt = transform_of(&k);
            with_tr(&new_tr, |t| t.children.push(kt));
        }
    }
    Some(new_go)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_added_button_follows_the_theme_of_the_one_it_was_copied_from() {
        let button = |color: f32| native(0, Box::new(Comp { go: Value::Null, enabled: true, awoken: true, started: true, k: CK::Image(Box::new(ImageD {
            sprite: Value::Null, color: [color; 4], typ: 1, fill_center: true, fill_method: 0, fill_amount: 1.0, fill_origin: 0,
            clockwise: true, preserve_aspect: false, raycast: true,
        })) }));
        let (from, to) = (button(0.5), button(1.0));
        Repage { twins: vec![(from, to.clone())], ..Default::default() }.restyle();
        assert_eq!(with_comp(&to, |c| match &c.k { CK::Image(i) => i.color, _ => [0.0; 4] }), Some([0.5; 4]));
    }
}
