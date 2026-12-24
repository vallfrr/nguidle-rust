//! PC presentation rectangles. Game scripts keep their original RectTransforms.
use crate::ui::{child_xf, xf, Xf};
use crate::unity::{go_of, with_comp, with_go, with_tr, SelKind, CK};
use crate::value::Value;
use crate::vm::FxMap;
use crate::Vm;
use std::{collections::HashSet, rc::Rc};

const BASE: f32 = 960.0;
const CONTENT_LEFT: f32 = 292.0;

#[derive(Default)]
pub struct DesktopLayout {
    pub pc_resolutions: bool,
    /// console mode (`docs/CONSOLE-MODE.md`): the menu column is hidden and the page takes its width
    pub console: bool,
    /// console mode with L held: the menu list is laid over the player column
    pub console_hold: bool,
    /// console mode: game rows shown on screen (the rest of the 600 rows is zoomed out of view)
    pub console_view_h: f32,
    /// A welcome, progress or story screen owns the full viewport.
    pub(crate) console_modal: bool,
    /// console mode: what scrolls after the last rebuild (only what did not fit), and every scroll offset (game rows),
    /// kept across rebuilds by the scroll block's transform or the left-hand menu list
    pub regions: Vec<ScrollRegion>,
    pub pans: FxMap<usize, f32>,
    /// console mode: nodes whose children are clipped to a rectangle (x0, y0, x1, y1; game rows, y down): a scrolling page's
    /// frame stays put and only its inside slides
    clips: FxMap<usize, ScrollClip>,
    width: f32,
    /// console mode: how far left the page moved (the menu column's width)
    shift: f32,
    canvas: Value,
    rects: FxMap<usize, Xf>,
    text_fit: HashSet<usize>,
    /// texts shown with their blank lines tidied (see `tidy_text`), by node
    tidy: FxMap<usize, u8>,
    /// text shown instead of a node's own (a page button named by its number)
    relabel: FxMap<usize, String>,
    /// frames not drawn (a separator removed to win rows)
    frameless: HashSet<usize>,
    /// parts sized for the rows shown before the page is fitted: they keep their size and take no rows from it
    rigid: HashSet<usize>,
    /// nodes that slide with the scrolled block of their page (a button that belongs to its content)
    follow: Vec<&'static str>,
    /// rows of the frames' top and bottom lines seen by the last rows_of walk (a gap holding one keeps room for it)
    frame_edges: std::cell::RefCell<Vec<f32>>,
    /// the scene's own rectangle of the scroll block (its children are placed relative to it)
    holder: FxMap<usize, Xf>,
    /// the page is drawn art: its rows are scaled evenly (nothing is trimmed) so texts stay on their art
    uniform: bool,
    /// the page has no scroll block (it is pressed to fit instead)
    no_block: bool,
    /// cell grids that may be shrunk (together, same factor) when the page does not fit, before anything scrolls
    grids: Vec<Vec<(Value, Xf)>>,
    grid_pending: bool,
    /// scroll views whose bar is not shown (they still scroll)
    quiet: Vec<&'static str>,
    /// rows_of counts what is below the screen too (measuring a scroll view's content)
    unclipped: std::cell::Cell<bool>,
    /// what the rectangles were computed from (none: compute them again)
    stamp: Option<Stamp>,
    /// the texts measured by the last rebuild
    measured: std::cell::RefCell<Vec<Measured>>,
}

/// Everything a rebuild reads that is not the scene (whose changes bump the epochs).
#[derive(Clone, PartialEq)]
struct Stamp {
    epochs: (u32, u32, u32),
    view: [u32; 2],
    console: [bool; 2],
    pans: Vec<(usize, u32)>,
    slots: [usize; 3],
}

struct Measured {
    comp: Value,
    width: f32,
    tidy: u8,
    text: String,
    height: Option<f32>,
}

/// Something that scrolls in console mode. `view` is on screen (x0, y0, x1, y1; rows, y down); `extra` rows are hidden
/// by the console squeeze. A game scroll view (`native`, its ScrollRect) also scrolls by itself over `native_range`.
#[derive(Clone)]
pub struct ScrollRegion {
    pub key: usize,
    owner: usize,
    pub view: [f32; 4],
    pub extra: f32,
    pub native: Value,
    pub native_range: f32,
    pub native_off: f32,
    pub track: [f32; 4],
    content: f32,
    /// its position counts from the end (a log)
    pub from_end: bool,
}

#[derive(Clone, Copy)]
struct ScrollClip {
    bounds: [f32; 4],
    rows: Option<&'static str>,
}

struct ScrollBlock {
    node: Value,
    rect: Xf,
    /// the node's own rectangle before `rect` (the bounds of its children) took its place
    original: Xf,
    rows: Option<&'static str>,
    header: f32,
}

fn scrolls_with_block(go: &Value, rows: Option<&str>) -> bool {
    with_go(go, |g| {
        !g.name.starts_with("Middle Bolt") && rows.is_none_or(|prefix| g.name.starts_with(prefix))
    }).unwrap_or(false)
}

impl ScrollRegion {
    pub(crate) fn grip(&self, pan: f32) -> (f32, f32) {
        let [x0, top, x1, bottom] = self.track;
        let h = bottom - top;
        let length = (h * (self.view[3] - self.view[1]) / self.content).clamp((x1 - x0).min(h), h);
        let extent = (self.extra + self.native_range).max(0.01);
        let start = top + (h - length) * ((self.native_off + pan) / extent).clamp(0.0, 1.0);
        (start, length)
    }
}

/// Bounding box (x0, y0, x1, y1; rows, y down) of a group of cells.
fn group_bounds(group: &[(Value, Xf)]) -> Option<[f32; 4]> {
    group.iter().map(|(_, x)| { let (t, b) = vertical_bounds(*x); [left(*x), t, left(*x) + width(*x), b] })
        .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
}

/// A scroll view shown by the page: its rows (y down) and how many of them its content really takes.
#[derive(Clone)]
struct ListSpan {
    tr: Value,
    top: f32,
    bottom: f32,
    real: f32,
    /// the same without the view's height as a ceiling (a content longer than the view)
    full: f32,
    /// rows its content needs to move down to start clear of the frame line that clips it once it scrolls
    head: f32,
}

/// The game's panel frame line is this thick.
const FRAME_LINE: f32 = 8.0;

pub const COLUMN: usize = 2;
pub const LIST: usize = 3;
/// rows kept around content, between two contents, at the frame edges, and the shortest a scroll view gets
const PAD: f32 = 1.0;
const GAP: f32 = 6.0;
const TIGHT_GAP: f32 = 2.0;
const EDGE_GAP: f32 = 14.0;
const SETTINGS_EDGE_GAP: f32 = 6.0;
const LIST_MIN: f32 = 110.0;
/// How short a game scroll view (a story, a log, a list) may be made before the rest of the page scrolls: a few lines of text.
const LIST_FLOOR: f32 = 56.0;
/// a scroll view with less than this to show is still this tall
const LIST_MIN_REAL: f32 = 24.0;
/// the smallest a cell grid is made (share of its size)
const GRID_MIN: f32 = 0.56;
/// Margin above and below the menu list shown by holding L.
/// share of a page's rows that may be pressed together rather than scrolled
const SQUEEZE: f32 = 0.16;

fn framed(go: &Value) -> bool {
    with_go(go, |g| g.comps.iter().any(|c| {
        with_comp(c, |c| match &c.k {
            CK::Image(i) if c.enabled && i.typ == 1 => with_comp(&i.sprite, |s| {
                matches!(&s.k, CK::Sprite(sprite) if sprite.border.iter().any(|edge| *edge > 0.0))
            }).unwrap_or(false),
            _ => false,
        }).unwrap_or(false)
    })).unwrap_or(false)
}

pub(crate) fn scroll_bar(go: &Value) -> bool {
    with_go(go, |g| g.comps.iter().any(|c| {
        with_comp(c, |c| matches!(&c.k, CK::Sel(s) if s.kind == SelKind::Scrollbar)).unwrap_or(false)
    })).unwrap_or(false)
}

/// The panels of the inventory's upper half, the one on top first: (panel, its scroll view of bonuses, the text inside).
const BONUS_LISTS: &[(&str, &str, &str)] = &[
    ("Daycare Panel + AllDaycare Controller", "", ""), ("MacGuffin Panel", "Scroll Rect", "Macguffin Text"), ("Current Equipment", "Scrollrect", "Equipment Stats"),
];

fn bonus_list(tr: &Value) -> bool {
    let named = |tr: &Value, name: &str| with_go(&go_of(tr), |g| g.name == name).unwrap_or(false);
    BONUS_LISTS.iter().any(|(panel, view, _)| named(tr, view) && with_tr(tr, |t| t.parent.clone()).is_some_and(|parent| named(&parent, panel)))
}

fn frame_corner(go: &Value) -> bool {
    with_go(go, |g| g.name.starts_with("Middle Bolt")).unwrap_or(false)
}

/// The game's vertical scroll views, by the transform that clips them (viewport, else the ScrollRect itself).
fn scroll_views(vm: &Vm) -> FxMap<usize, Value> {
    let mut out = FxMap::default();
    for comp in &vm.eng.scrollrects {
        let vp = with_comp(comp, |c| match &c.k {
            CK::ScrollRect { viewport, content, vertical, .. } if c.enabled && *vertical && !content.is_null() =>
                Some(if viewport.is_null() { with_go(&c.go, |g| g.transform.clone()).unwrap_or_default() } else { viewport.clone() }),
            _ => None,
        }).flatten();
        if let Some(k) = vp.as_ref().and_then(id) {
            out.insert(k, comp.clone());
        }
    }
    out
}

/// How far a game scroll view has scrolled by itself (rows).
pub fn native_offset(vm: &Vm, comp: &Value) -> f32 {
    native_scroll(vm, comp).1
}

/// A game scroll view's own scroll state (range and offset in rows).
fn native_scroll(vm: &Vm, comp: &Value) -> (f32, f32) {
    let Some((content, viewport, go)) = with_comp(comp, |c| match &c.k {
        CK::ScrollRect { content, viewport, .. } => Some((content.clone(), viewport.clone(), c.go.clone())),
        _ => None,
    }).flatten() else { return (0.0, 0.0) };
    let vp = if viewport.is_null() { with_go(&go, |g| g.transform.clone()).unwrap_or_default() } else { viewport };
    let (cx, vx) = (xf(vm, &content), xf(vm, &vp));
    let (ch, vh) = (cx.h * cx.scale[1].abs(), vx.h * vx.scale[1].abs());
    let top = |x: Xf, h: f32| x.origin[1] + (1.0 - x.pivot[1]) * h;
    let range = (ch - vh).max(0.0);
    let off = (top(cx, ch) - top(vx, vh)).clamp(0.0, range);
    (range, off)
}

#[derive(Clone, Copy)]
struct Columns {
    left: f32,
    width: f32,
    growth: f32,
    /// horizontal move of the whole table (console mode: the page starts where the menu column was)
    moved: f32,
}

#[derive(Clone, Copy)]
enum Area {
    Flow,
    Table(Columns),
    Title,
    Inventory,
    Adventure,
    Moves,
    Boss,
    Wandoos,
    EdgeBolts,
    Wishes,
    Grid,
    Equipment,
    Bag,
    Slots,
    Fixed,
    /// uniform horizontal stretch of a whole subtree (the console menu list widened to the player column)
    Scale,
}

impl DesktopLayout {
    pub fn set_width(&mut self, width: f32) {
        // console mode zooms in: the logical width can be smaller than the game's 960 (the menu column's room is reused)
        let min = if self.console { 0.0 } else { BASE + 0.01 };
        self.width = if width.is_finite() && width > min { width } else { 0.0 };
        if self.width == 0.0 {
            self.stamp = None;
            self.rects.clear();
        }
    }

    /// Changes whenever a console scroll offset changes (cached quads of the subtrees below a fixed frame depend on it).
    pub fn pan_stamp(&self) -> f32 {
        self.pans.values().sum::<f32>() + self.pans.len() as f32 * 0.001 + f32::from(u8::from(self.console))
    }

    /// The layout's result as text lines, for `check`.
    fn picture(&self) -> Vec<String> {
        // a bar's own rectangle is placed again without a rebuild: compared to a tenth of a row
        let n = |v: f32| (v * 10.0).round() / 10.0 + 0.0;
        let mut out: Vec<String> = self.rects.iter().map(|(k, r)| format!("rect {k:x} {:?}", [r.origin[0], r.origin[1], r.w, r.h, r.scale[0], r.scale[1]].map(n))).collect();
        out.extend(self.clips.iter().map(|(k, c)| format!("clip {k:x} {:?} {:?}", c.bounds, c.rows)));
        out.extend(self.tidy.iter().map(|t| format!("tidy {t:?}")));
        out.extend(self.relabel.iter().map(|t| format!("relabel {t:?}")));
        out.extend(self.frameless.iter().map(|t| format!("frameless {t:?}")));
        out.extend(self.text_fit.iter().map(|t| format!("text_fit {t:?}")));
        out.extend(self.regions.iter().map(|r| format!("region {} {:?} {} {} {} {:?} {}", r.key, r.view, r.extra, r.native_range, r.native_off, r.track, r.content)));
        out.extend(self.pans.iter().map(|p| format!("pan {p:?}")));
        out.push(format!("modal {} shift {}", self.console_modal, self.shift));
        out.sort();
        out
    }

    pub(crate) fn clip_scroll_child(&self, parent: &Value, child: &Value) -> Option<[f32; 4]> {
        let clip = self.clips.get(&id(parent)?)?;
        scrolls_with_block(&go_of(child), clip.rows).then_some(clip.bounds)
    }

    pub(crate) fn scrollbar_for(&self, node: &Value) -> Option<&ScrollRegion> {
        let owner = id(node)?;
        self.regions.iter().find(|region| region.owner == owner)
    }

    pub(crate) fn content_left(&self) -> f32 {
        CONTENT_LEFT - self.shift
    }

    pub(crate) fn tidy_mode(&self, tr: &Value) -> u8 {
        id(tr).and_then(|key| self.tidy.get(&key).copied()).unwrap_or(0)
    }

    pub(crate) fn relabel(&self, tr: &Value) -> Option<&str> {
        id(tr).and_then(|key| self.relabel.get(&key)).map(String::as_str)
    }

    pub(crate) fn frameless(&self, tr: &Value) -> bool {
        id(tr).is_some_and(|key| self.frameless.contains(&key))
    }

    pub(crate) fn fits_text(&self, tr: &Value) -> bool {
        id(tr).is_some_and(|key| self.text_fit.contains(&key))
    }

    pub(crate) fn reset_console(&mut self) {
        self.console = false;
        self.console_hold = false;
        self.console_view_h = 0.0;
        self.console_modal = false;
        self.shift = 0.0;
        self.stamp = None;
        self.rects.clear();
        self.clips.clear();
        self.text_fit.clear();
        self.tidy.clear();
        self.relabel.clear();
        self.frameless.clear();
        self.rigid.clear();
        self.follow.clear();
        self.grids.clear();
        self.quiet.clear();
        self.holder.clear();
        self.grid_pending = false;
        self.no_block = false;
        self.uniform = false;
        self.pans.clear();
        self.regions.clear();
    }

    pub fn width(&self) -> f32 {
        if self.console && self.width > 0.0 { self.width } else { self.width.max(BASE) }
    }

    pub(crate) fn rect(&self, tr: &Value) -> Option<Xf> {
        self.rects.get(&id(tr)?).copied()
    }

    fn stamp(&self, vm: &Vm) -> Stamp {
        let key = |v: Option<Value>| v.as_ref().and_then(id).unwrap_or(0);
        let (panel, shade) = crate::save_slots::content_panels(vm).unzip();
        Stamp {
            epochs: crate::unity::layout_epochs(),
            view: [self.width.to_bits(), self.console_view_h.to_bits()],
            console: [self.console, self.console_hold],
            // a region at its top is the same as one never scrolled
            pans: self.pans.iter().filter(|(_, pan)| **pan != 0.0).map(|(k, pan)| (*k, pan.to_bits())).collect(),
            slots: [key(panel), key(shade), key(crate::save_slots::steam_achievements_panel(vm))],
        }
    }

    /// Whether the last rebuild still holds: nothing moved, and the texts that changed are as tall as before.
    fn holds(&mut self, vm: &Vm) -> bool {
        let Some(old) = self.stamp.take() else { return false };
        let mut now = self.stamp(vm);
        let texts = std::mem::replace(&mut now.epochs.2, old.epochs.2);
        if now != old {
            return false;
        }
        if texts != old.epochs.2 && self.measured.borrow_mut().iter_mut().any(|m| {
            let text = written(&m.comp);
            text != m.text && {
                m.text = text;
                crate::render::measure_text(vm, &m.comp, Some(m.width), m.tidy).map(|(_, h)| h) != m.height
            }
        }) {
            return false;
        }
        now.epochs.2 = texts;
        self.stamp = Some(now);
        true
    }

    fn measure(&self, vm: &Vm, comp: &Value, width: f32, tidy: u8) -> Option<f32> {
        let height = crate::render::measure_text(vm, comp, Some(width), tidy).map(|(_, h)| h);
        self.measured.borrow_mut().push(Measured { comp: comp.clone(), width, tidy, text: written(comp), height });
        height
    }

    fn rebuild(&mut self, vm: &Vm) {
        self.measured.borrow_mut().clear();
        self.rects.clear();
        self.clips.clear();
        self.text_fit.clear();
        self.tidy.clear();
        self.relabel.clear();
        self.frameless.clear();
        self.rigid.clear();
        self.follow.clear();
        self.grids.clear();
        self.quiet.clear();
        self.holder.clear();
        self.grid_pending = false;
        self.no_block = false;
        self.uniform = false;
        self.shift = 0.0;
        self.console_modal = false;
        let extra = self.width() - BASE;
        if extra <= 0.0 && !self.console {
            return;
        }
        if self.canvas.is_null() {
            self.canvas = vm.eng.gos.iter().find_map(|go| {
                with_go(go, |g| (g.name == "Canvas").then(|| g.transform.clone())).flatten()
            }).unwrap_or_default();
        }
        let canvas = xf(vm, &self.canvas);
        // the menu column and the player column: panels inside full-screen canvases
        let panel = |canvas_name: &str, panel_name: &str| {
            let root = children(&self.canvas).into_iter().find(|root| with_go(&go_of(root), |g| g.name == canvas_name).unwrap_or(false))?;
            let root_rect = child_rect(&canvas, &root)?;
            let node = children(&root).into_iter().find(|n| with_go(&go_of(n), |g| g.name == panel_name).unwrap_or(false))?;
            let rect = child_rect(&root_rect, &node)?;
            Some((node, rect))
        };
        let features = panel("Features Canvas", "Features Panel");
        let player = panel("Player Panel Canvas", "Player Panel");
        let (features_v, player_v) = (features.clone(), player.clone());
        // console mode: the page starts where the menu column started
        let shift = if self.console { features.as_ref().map_or(0.0, |(_, f)| (CONTENT_LEFT - left(*f)).max(0.0)) } else { 0.0 };
        self.shift = shift;
        for root in children(&self.canvas) {
            let Some(original) = child_rect(&canvas, &root) else { continue };
            let label = with_go(&go_of(&root), |g| g.name.clone()).unwrap_or_default();
            if label == "Box Canvas" {
                for overlay in children(&root) {
                    let Some(x) = child_rect(&original, &overlay) else { continue };
                    let name = with_go(&go_of(&overlay), |g| g.name.clone()).unwrap_or_default();
                    // The renderer places hover help after text layout.
                    if name.starts_with("Hover Tooltip") {
                        continue;
                    }
                    if !visible(x) {
                        continue;
                    }
                    let full = left(x).abs() < 40.0 && width(x) >= 890.0;
                    let target = if full {
                        horizontal(x, left(x), width(x) + extra)
                    } else {
                        horizontal(x, left(x) + extra / 2.0, width(x))
                    };
                    let area = if name == "Main Menu Screen" { Area::Title } else { Area::Flow };
                    self.place(&overlay, x, target, area);
                }
            } else if content_panel(original) {
                let area = if label == "Inventory Menu Canvas" { Area::Inventory } else { Area::Flow };
                self.place(&root, original, horizontal(original, left(original) - shift, width(original) + extra + shift), area);
            } else if label == "Test Canvas 2" || label == "Train Attack Menu Canvas" {
                // The input strip and initial training panel are placed independently of their parent.
                for child in children(&root) {
                    let Some(x) = child_rect(&original, &child) else { continue };
                    if content_panel(x) {
                        self.place(&child, x, horizontal(x, left(x) - shift, width(x) + extra + shift), Area::Flow);
                    }
                }
            } else if label.starts_with("End Panel") || label == "Tutorial Panel" {
                if visible(original) && width(original) >= 890.0 && left(original).abs() < 40.0 {
                    self.place(&root, original, horizontal(original, left(original), width(original) + extra), Area::Flow);
                }
            }
        }
        if self.console && self.console_view_h > 0.0 {
            self.console_vertical(vm, canvas, features_v, player_v);
        }
        self.place_stamps(vm);
    }

    /// Console mode, after the horizontal layout: fits each column and the page into the rows shown on screen.
    /// Order of the squeeze: empty bands first, then the game's own scroll views (a skill list, the augment list...);
    /// only what still does not fit scrolls, with a scrollbar. At 100 % nothing moves.
    fn console_vertical(&mut self, vm: &Vm, canvas: Xf, features: Option<(Value, Xf)>, player: Option<(Value, Xf)>) {
        let v = self.console_view_h.min(600.0);
        self.regions.clear();
        let views = scroll_views(vm);
        let right = self.width();
        let roots: Vec<(String, Value, Xf)> = children(&self.canvas).into_iter().filter_map(|root| {
            let name = with_go(&go_of(&root), |g| (g.active && !g.port_hidden).then(|| g.name.clone())).flatten()?;
            let x = self.now(&root, &canvas)?;
            Some((name, root, x))
        }).collect();
        let boxes = roots.iter().find(|(n, _, _)| n == "Box Canvas");
        let fills_screen = |at: Xf| visible(at) && left(at).abs() < 40.0 &&
            width(at) >= 800.0 && (vertical_bounds(at).0).abs() < 40.0;
        let full_screen = boxes.and_then(|(_, root, x)| {
            children(root).into_iter().find_map(|node| {
                let is_screen = with_go(&go_of(&node), |g| g.active && !g.port_hidden &&
                    matches!(g.name.as_str(), "Main Menu Screen" | "Splash Screen" | "Start Panel")).unwrap_or(false);
                let at = self.now(&node, x)?;
                (is_screen && fills_screen(at)).then_some((node, at))
            })
        }).or_else(|| roots.iter().find(|(name, _, at)| name.starts_with("End Panel") && fills_screen(*at))
            .map(|(_, node, at)| (node.clone(), *at)));
        if let Some((screen, at)) = full_screen.filter(|_| !crate::save_slots::covers_game_content(vm)) {
            self.console_modal = true;
            if v < 599.5 {
                self.prepare_story(&screen, at);
            }
            let has_notes = with_go(&go_of(&screen), |g| g.name == "Splash Screen").unwrap_or(false);
            self.fit(vm, &[(screen.clone(), at)], v, &views, has_notes, false);
            if has_notes { self.offline_gains(vm, &screen, &views); }
            // the home screen's title is a little larger on a console's small screen (maintainer's request)
            if let Some(title) = children(&screen).into_iter().find(|n| with_go(&go_of(n), |g| g.name == "Title (1)").unwrap_or(false)) {
                if let Some(x) = id(&title).and_then(|k| self.rects.get(&k).copied()) {
                    let grown = 1.25;
                    let centre = |x: Xf| [x.origin[0] + (0.5 - x.pivot[0]) * x.w * x.scale[0], x.origin[1] + (0.5 - x.pivot[1]) * x.h * x.scale[1]];
                    let mut big = x;
                    big.scale = [x.scale[0] * grown, x.scale[1] * grown];
                    let (before, after) = (centre(x), centre(big));
                    big.origin = [big.origin[0] + before[0] - after[0], big.origin[1] + before[1] - after[1] - 4.0];
                    self.map_rects(&title, x, &|r| if r.origin == x.origin && r.w == x.w { big } else { r });
                    for child in children(&title) {
                        if let Some(cx) = child_rect(&big, &child) {
                            self.map_rects(&child, cx, &|r| r);
                        }
                    }
                }
            }
            return;
        }
        // the player column, with the bolts on its section joints
        if let Some((node, rect)) = player.clone().filter(|_| !self.console_hold) {
            let at = id(&node).and_then(|k| self.rects.get(&k).copied()).unwrap_or(rect);
            // its title stands midway between the frame line and the first box
            let mut title = vec![];
            self.texts_where(&node, at, &|t| t.contains("STATS"), &mut title);
            for (text, x) in title {
                self.slide(&text, x, [0.0, -3.0]);
            }
            // the HP stay on one line, off the ends of their bar, however long the number's name is
            if let Some((text, x)) = self.named(&node, at, "HP Bar").and_then(|(bar, bx)| self.named(&bar, bx, "Text")) {
                if let Some(key) = id(&text) {
                    self.tidy.insert(key, 5);
                    self.text_fit.insert(key);
                    self.rects.insert(key, horizontal(x, left(x) + 5.0, width(x) - 10.0));
                }
            }
            let mut parts = vec![(node, at)];
            for (_, bolt, x) in roots.iter().filter(|(n, _, x)| n.starts_with("Middle Bolt") && left(*x) < 200.0) {
                let y = 600.0 - x.origin[1];
                if y < 30.0 || y > 570.0 {
                    // The fixed corner follows the frame edge, even when the column's contents squeeze.
                    let mut fixed = *x;
                    if y > 570.0 {
                        fixed.origin[1] += 600.0 - v;
                    }
                    self.rects.insert(id(bolt).unwrap(), fixed);
                } else {
                    parts.push((bolt.clone(), *x));
                }
            }
            self.fit(vm, &parts, v, &views, false, true);
        }
        // the menu list (L held): every slot of the game's list at the game's own size, over the player column, in one
        // column or, when the rows shown are too few, in more; nothing scrolls (slots not revealed yet keep their place)
        if let Some((node, f)) = features.filter(|_| self.console_hold) {
            // the frame is the player column's own rectangle: its corners and the page's junction bolts make the same pieces
            let column = player.as_ref().map_or((0.0, width(f)), |(_, p)| (left(*p), width(*p)));
            self.lay_out_list(vm, &node, f, column, v);
            self.fix_corner_bolts(&roots, v);
        }
        if let Some((panel, shade)) = crate::save_slots::content_panels(vm) {
            let left = self.content_left();
            let at = horizontal(xf(vm, &panel), left, right - left);
            let shade_rect = horizontal(xf(vm, &shade), 0.0, left);
            self.rects.insert(id(&shade).unwrap(), vertical(shade_rect, 0.0, v));
            self.fit(vm, &[(panel, at)], v, &views, false, false);
            return;
        }
        // the page: every visible root except the columns and the pop-ups
        // (the game shows a menu by moving its panel onto the menu anchor: the canvas itself may stay parked)
        let mut page: Vec<(Value, Xf)> = vec![];
        for (n, r, x) in &roots {
            if matches!(n.as_str(), "Player Panel Canvas" | "Features Canvas" | "Small Menu Anchor" | "Big Menu Anchor" | "Box Canvas" | "Number Pad Canvas")
                || n.starts_with("Middle Bolt") {
                continue;
            }
            if self.shown(*x) {
                page.push((r.clone(), *x));
            } else {
                page.extend(children(r).into_iter().filter_map(|c| self.now(&c, x).filter(|cx| self.shown(*cx)).map(|cx| (c, cx))));
            }
        }
        self.tune(vm, &page, v);
        if std::env::var_os("NGU_TREE").is_some() {
            eprintln!("[tree] ----");
            for (r, x) in &page {
                self.dump_tree(r, *x, 0);
            }
        }
        if let Some(panel) = crate::save_slots::steam_achievements_panel(vm) {
            let left = self.content_left();
            let at = horizontal(xf(vm, &panel), left, right - left);
            page.push((panel.clone(), at));
            self.fit(vm, &page, v, &views, false, false);
            self.even_rows(&panel, at, "Achievement Grid");
        } else if v >= 599.5 || !self.fit_settings_columns(vm, &page, v) {
            self.fit(vm, &page, v, &views, true, false);
        }
        // where a page's bolt lands on top of one of the player column's on the seam between them, one is enough
        let column_bolts: Vec<f32> = roots.iter().filter(|(n, _, x)| n.starts_with("Middle Bolt") && left(*x) < 200.0)
            .filter_map(|(_, bolt, x)| id(bolt).and_then(|k| self.rects.get(&k).copied()).or(Some(*x)))
            .map(|x| { let (t, b) = vertical_bounds(x); (t + b) / 2.0 }).collect();
        let mut bolts = vec![];
        for (root, rx) in &page {
            self.bolts_at_seam(root, *rx, &mut bolts);
        }
        for (bolt, at) in bolts {
            let (t, b) = vertical_bounds(at);
            if column_bolts.iter().any(|y| (y - (t + b) / 2.0).abs() < 30.0) {
                self.banish(&bolt, at);
            }
        }
        // a page panel whose top line meets the seam just beside one of the player column's junctions would put two
        // plates on top of each other: that line is not drawn (maintainer: rather no line than overlapping bolts)
        let page_top = page.iter().map(|(_, x)| vertical_bounds(*x).0).fold(f32::MAX, f32::min);
        let mut panels = vec![];
        for (root, rx) in &page {
            for ch in children(root) {
                let Some(cx) = self.now(&ch, rx) else { continue };
                // the menu's own frame is the page, not a line in it: only the panels inside it
                for g in children(&ch) {
                    if let Some(gx) = self.now(&g, &cx) {
                        panels.push((g, gx));
                    }
                }
            }
        }
        // (the rows shown end the page: a panel that reaches them has no line there)
        let page_bottom = page.iter().map(|(_, x)| vertical_bounds(*x).1).fold(f32::MIN, f32::max).min(v);
        for (panel, px) in panels {
            let (t, b) = vertical_bounds(px);
            let button = with_go(&go_of(&panel), |g| g.comps.iter().any(|c| with_comp(c, |c| matches!(&c.k, CK::Sel(_))).unwrap_or(false))).unwrap_or(false);
            // (a panel set in from the page's edge puts no line on the seam)
            if left(px) > self.content_left() + 6.0 || !self.shown(px) || t < page_top + 40.0 || button || !framed(&go_of(&panel)) {
                continue;
            }
            if column_bolts.iter().any(|y| (y - t).abs() < 34.0) {
                self.drop_line(&page, &panel, t);
            } else if b < page_bottom - 40.0 && column_bolts.iter().any(|y| (y - b).abs() < 34.0) {
                self.drop_line(&page, &panel, b);
            }
        }
        // a bolt marks the end of a line: where no full-width line is drawn any more (a separator that was dropped,
        // squeezed away or never there) the bolt goes with it
        let mut lines: Vec<f32> = vec![];
        for (root, rx) in &page {
            if width(*rx) >= 600.0 && framed(&go_of(root)) && !self.frameless.contains(&id(root).unwrap_or(0)) {
                let (t, b) = vertical_bounds(*rx);
                lines.extend([t, b]);
            }
            self.line_edges(root, *rx, &mut lines);
        }
        let mut all = vec![];
        for (root, rx) in &page {
            self.all_bolts(root, *rx, &mut all);
        }
        for (bolt, at) in all {
            let (t, b) = vertical_bounds(at);
            let y = (t + b) / 2.0;
            if left(at) > -1000.0 && !lines.iter().any(|l| (l - y).abs() < 24.0) {
                if std::env::var_os("NGU_CONSOLE_DEBUG").is_some() {
                    eprintln!("[orphan bolt] y {y:.0} lines {lines:?}");
                }
                self.banish(&bolt, at);
            }
        }
        // pop-ups stay centred on the rows shown
        if let Some((_, root, x)) = boxes {
            let lift = (600.0 - v) / 2.0;
            self.remap(root, *x, &move |y| y - lift, 0.0);
        }
    }

    /// First descendant of `tr` with this name, with its rectangle as the layout holds it now.
    fn named(&self, tr: &Value, x: Xf, name: &str) -> Option<(Value, Xf)> {
        for ch in children(tr) {
            let Some(cx) = self.now(&ch, &x) else { continue };
            if with_go(&go_of(&ch), |g| g.active && !g.port_hidden && g.name == name).unwrap_or(false) {
                return Some((ch, cx));
            }
            if let Some(found) = self.named(&ch, cx, name) {
                return Some(found);
            }
        }
        None
    }

    fn named_all(&self, tr: &Value, x: Xf, name: &str, out: &mut Vec<(Value, Xf)>) {
        for ch in children(tr) {
            let Some(cx) = self.now(&ch, &x) else { continue };
            if with_go(&go_of(&ch), |g| g.active && !g.port_hidden && g.name == name).unwrap_or(false) {
                out.push((ch.clone(), cx));
            }
            self.named_all(&ch, cx, name, out);
        }
    }

    /// Nodes whose own text satisfies `ok`.
    fn texts_where(&self, tr: &Value, x: Xf, ok: &dyn Fn(&str) -> bool, out: &mut Vec<(Value, Xf)>) {
        for ch in children(tr) {
            let Some(cx) = self.now(&ch, &x) else { continue };
            let hit = with_go(&go_of(&ch), |g| g.active && !g.port_hidden && g.comps.iter().any(|c| with_comp(c, |c| matches!(&c.k, CK::Text(t) if c.enabled && ok(&t.text))).unwrap_or(false))).unwrap_or(false);
            if hit {
                out.push((ch.clone(), cx));
            }
            self.texts_where(&ch, cx, ok, out);
        }
    }

    /// Buttons whose label (a child text) satisfies `ok`.
    fn sel_with_text_where(&self, tr: &Value, x: Xf, ok: &dyn Fn(&str) -> bool) -> Vec<(Value, Xf)> {
        let mut out = vec![];
        for ch in children(tr) {
            let Some(cx) = self.now(&ch, &x) else { continue };
            let is_button = with_go(&go_of(&ch), |g| g.active && !g.port_hidden && g.comps.iter().any(|c| with_comp(c, |c| matches!(&c.k, CK::Sel(_))).unwrap_or(false))).unwrap_or(false);
            if is_button {
                let mut labels = vec![];
                self.texts_where(&ch, cx, ok, &mut labels);
                if !labels.is_empty() {
                    out.push((ch.clone(), cx));
                    continue;
                }
            }
            out.extend(self.sel_with_text_where(&ch, cx, ok));
        }
        out
    }

    /// The page's bolts on its left edge (where it meets the player column).
    fn bolts_at_seam(&self, tr: &Value, x: Xf, out: &mut Vec<(Value, Xf)>) {
        for ch in children(tr) {
            let Some(cx) = self.now(&ch, &x) else { continue };
            if with_go(&go_of(&ch), |g| g.active && !g.port_hidden && g.name.starts_with("Middle Bolt")).unwrap_or(false) && left(cx) < 200.0 {
                out.push((ch.clone(), cx));
            }
            self.bolts_at_seam(&ch, cx, out);
        }
    }

    fn named_in(&self, page: &[(Value, Xf)], name: &str) -> Option<(Value, Xf)> {
        page.iter().find_map(|(root, x)| {
            if with_go(&go_of(root), |g| g.name == name).unwrap_or(false) { Some((root.clone(), *x)) } else { self.named(root, *x, name) }
        })
    }

    /// Where the layout puts a node.
    fn laid(&self, vm: &Vm, tr: &Value) -> Xf {
        let parent = with_tr(tr, |t| t.parent.clone()).unwrap_or_default();
        self.rect(tr).or_else(|| if parent.is_null() { None } else { child_rect(&self.laid(vm, &parent), tr) }).unwrap_or_else(|| xf(vm, tr))
    }

    /// The shop's sale stamp, an overlay outside the page, stays on the item it is for, where the game puts it.
    fn place_stamps(&mut self, vm: &Vm) {
        for (stamp, item) in crate::motion::stamps(vm) {
            let (at, of) = (xf(vm, &stamp), xf(vm, &item));
            let shake = [at.origin[0] - of.origin[0], at.origin[1] - of.origin[1]];
            if shake.iter().all(|d| d.abs() <= crate::motion::SHAKE) {
                let (now, laid) = (self.laid(vm, &stamp), self.laid(vm, &item));
                self.slide(&stamp, now, [laid.origin[0] + shake[0] - now.origin[0], laid.origin[1] + shake[1] - now.origin[1]]);
            }
        }
    }

    /// Drops the rectangles laid out for a subtree: it is placed again from its scene rectangles.
    fn forget(&mut self, tr: &Value) {
        if let Some(key) = id(tr) {
            self.rects.remove(&key);
        }
        for ch in children(tr) {
            self.forget(&ch);
        }
    }

    /// A panel's frame is not drawn (the line it puts between the title and the rest goes), nor the page's bolts on
    /// that line (`y`).
    fn drop_line(&mut self, page: &[(Value, Xf)], panel: &Value, y: f32) {
        if let Some(key) = id(panel) {
            self.frameless.insert(key);
        }
        let mut bolts = vec![];
        for (root, rx) in page {
            self.all_bolts(root, *rx, &mut bolts);
        }
        for (bolt, at) in bolts {
            let (t, b) = vertical_bounds(at);
            if ((t + b) / 2.0 - y).abs() < 20.0 {
                self.banish(&bolt, at);
            }
        }
    }

    /// Rows (top and bottom edges) of the full-width framed panels that are drawn, below `tr`.
    fn line_edges(&self, tr: &Value, x: Xf, out: &mut Vec<f32>) {
        for ch in children(tr) {
            let Some(cx) = self.now(&ch, &x) else { continue };
            let go = go_of(&ch);
            if !with_go(&go, |g| g.active && !g.port_hidden).unwrap_or(false) {
                continue;
            }
            if width(cx) >= 600.0 && self.shown(cx) && framed(&go) && !self.frameless.contains(&id(&ch).unwrap_or(0)) {
                let (t, b) = vertical_bounds(cx);
                out.extend([t, b]);
            }
            self.line_edges(&ch, cx, out);
        }
    }

    fn all_bolts(&self, tr: &Value, x: Xf, out: &mut Vec<(Value, Xf)>) {
        for ch in children(tr) {
            let Some(cx) = self.now(&ch, &x) else { continue };
            if with_go(&go_of(&ch), |g| g.active && !g.port_hidden && g.name.starts_with("Middle Bolt")).unwrap_or(false) {
                out.push((ch.clone(), cx));
            }
            self.all_bolts(&ch, cx, out);
        }
    }

    /// Gives a node a new rectangle without moving its children (they keep the rectangles they have now).
    fn resize_own(&mut self, tr: &Value, now: Xf, to: Xf) {
        for child in children(tr) {
            if let Some(cx) = self.now(&child, &now) {
                self.map_rects(&child, cx, &|r| r);
            }
        }
        if let Some(key) = id(tr) {
            self.rects.insert(key, to);
        }
    }

    /// Puts a subtree away (off the left edge: nothing measures it, nothing draws it on screen).
    fn banish(&mut self, tr: &Value, x: Xf) {
        self.map_rects(tr, x, &|r| horizontal(r, left(r) - 4000.0, width(r)));
    }

    /// Scales a subtree about a point (rows, y down): sizes and positions together, so a square stays a square.
    fn scale_about(&mut self, tr: &Value, x: Xf, at: [f32; 2], k: f32) {
        self.map_rects(tr, x, &|r| {
            let (t, b) = vertical_bounds(r);
            let moved = horizontal(r, at[0] + (left(r) - at[0]) * k, width(r) * k);
            vertical(moved, at[1] + (t - at[1]) * k, (b - t) * k)
        });
    }

    /// Whether a presented rectangle is on the page. At the 100 % text size the page is wider than the game's own 960 units.
    fn shown(&self, x: Xf) -> bool {
        visible_within(x, self.width())
    }

    /// The visible cells of a grid.
    fn cells(&self, grid: &Value, gx: Xf) -> Vec<(Value, Xf)> {
        children(grid).into_iter().filter_map(|n| {
            let at = self.now(&n, &gx)?;
            (with_go(&go_of(&n), |g| g.active && !g.port_hidden).unwrap_or(false) && self.shown(at)).then_some((n, at))
        }).collect()
    }

    /// Spreads a fitted grid's rows evenly between the first and the last: the texts beside it do not shift them.
    fn even_rows(&mut self, tr: &Value, x: Xf, name: &str) {
        let Some((grid, gx)) = self.named(tr, x, name) else { return };
        let cells = self.cells(&grid, gx);
        let mut tops: Vec<f32> = cells.iter().map(|(_, x)| vertical_bounds(*x).0).collect();
        tops.sort_by(f32::total_cmp);
        tops.dedup_by(|a, b| (*a - *b).abs() < 1.0);
        let Some((&first, &last)) = tops.first().zip(tops.last()) else { return };
        for (cell, at) in cells {
            let top = vertical_bounds(at).0;
            let row = tops.iter().filter(|t| **t < top - 1.0).count();
            let want = first + (last - first) * row as f32 / (tops.len() - 1).max(1) as f32;
            self.slide(&cell, at, [0.0, top - want]);
        }
    }

    /// The top of the highest visible child.
    fn cells_top(&self, group: &Value, gx: Xf) -> Option<f32> {
        self.cells(group, gx).iter().map(|(_, x)| vertical_bounds(*x).0).reduce(f32::min)
    }

    /// Scales a group of cells about the middle of its top edge.
    fn scale_group(&mut self, group: &[(Value, Xf)], k: f32) {
        let Some([x0, y0, x1, _]) = group_bounds(group) else { return };
        for (tr, x) in group {
            self.scale_about(tr, *x, [(x0 + x1) / 2.0, y0], k);
        }
    }

    /// The rows a node's text really takes at its width (`tidy`: see `tidy_text`).
    fn text_height(&self, vm: &Vm, tr: &Value, x: Xf, tidy: u8) -> Option<f32> {
        let comp = with_go(&go_of(tr), |g| g.comps.iter().find(|c| with_comp(c, |c| c.enabled && matches!(c.k, CK::Text(_))).unwrap_or(false)).cloned()).flatten()?;
        self.measure(vm, &comp, width(x), tidy)
    }

    /// Lays a grid's visible cells out again in `cols` columns (reading order kept), centred between `area`'s left and
    /// right; columns come closer only if they would not fit.
    fn regrid(&mut self, grid: &Value, gx: Xf, cols: usize, area: [f32; 2]) {
        let mut cells = self.cells(grid, gx);
        if cells.len() < 2 || cols < 2 {
            return;
        }
        cells.sort_by(|a, b| (vertical_bounds(a.1).0.round(), left(a.1)).partial_cmp(&(vertical_bounds(b.1).0.round(), left(b.1))).unwrap_or(std::cmp::Ordering::Equal));
        let (first, w) = (cells[0].1, width(cells[0].1));
        let top = vertical_bounds(first).0;
        let row_step = cells.iter().map(|(_, x)| vertical_bounds(*x).0 - top).find(|d| *d > 1.0).unwrap_or(vertical_bounds(first).1 - top);
        let col_step = cells.iter().filter(|(_, x)| (vertical_bounds(*x).0 - top).abs() < 1.0).map(|(_, x)| left(*x) - left(first)).find(|d| *d > 1.0).unwrap_or(w);
        let span = area[1] - area[0];
        let step = col_step.min((span - w) / (cols - 1) as f32);
        let x0 = area[0] + (span - (step * (cols - 1) as f32 + w)) / 2.0;
        for (k, (n, x)) in cells.iter().enumerate() {
            let (dx, dy) = (x0 + (k % cols) as f32 * step - left(*x), top + (k / cols) as f32 * row_step - vertical_bounds(*x).0);
            self.map_rects(n, *x, &|r| { let (t, b) = vertical_bounds(r); vertical(horizontal(r, left(r) + dx, width(r)), t + dy, b - t) });
        }
    }

    /// Per-screen adjustments asked by the maintainer (28-29 Nov 2026), made on the page's presented rectangles before
    /// it is fitted: parts that waste rows are tidied, tightened or put away. Everything is found by the game's own names.
    fn tune(&mut self, vm: &Vm, page: &[(Value, Xf)], target: f32) {
        self.grid_pending = true;
        let tidy = |this: &mut Self, tr: &Value, mode: u8| {
            if let Some(key) = id(tr) {
                this.tidy.insert(key, mode);
            }
        };
        // Basic Training: the help button belongs to the defense panel and slides with it
        if self.named_in(page, "Train Attack Menu + Scripts").is_some() {
            self.follow.push("WTF Button (2)");
        }
        // Time Machine: the title's parenthesis is dropped to give its rows back
        if let (Some(_), Some((sub, x))) = (self.named_in(page, "Time Machine + Script"), self.named_in(page, "subtitle")) {
            self.banish(&sub, x);
        }
        // Adventure: the two fighters' texts lose their blank lines and the picture is a little smaller (still square, centred)
        if let Some((menu, mx)) = self.named_in(page, "Adventure Menu") {
            for (parent, text) in [("Player Display", "Player"), ("Enemy Display", "Enemy")] {
                if let Some((p, px)) = self.named(&menu, mx, parent) {
                    if let Some((t, _)) = self.named(&p, px, text) {
                        tidy(self, &t, 3);
                    }
                }
            }
            // each fighter's HP bar comes up under its text, and the picture (square, centred) starts at their top
            for (parent, text, bar) in [("Player Display", "Player", "Character HP Bar"), ("Enemy Display", "Enemy", "Enemy HP Bar")] {
                let Some((p, px)) = self.named(&menu, mx, parent) else { continue };
                let (Some((t, tx)), Some((b, bx))) = (self.named(&p, px, text), self.named(&p, px, bar)) else { continue };
                let Some(real) = self.text_height(vm, &t, tx, 3) else { continue };
                let background = self.named(&b, bx, "Background").map_or(bx, |(_, x)| x);
                let want = vertical_bounds(tx).0 + real + 5.0;
                let dy = want - vertical_bounds(background).0;
                if dy < 0.0 {
                    self.map_rects(&b, bx, &|r| { let (t, bottom) = vertical_bounds(r); vertical(r, t + dy, bottom - t) });
                }
            }
            // the fighters' boxes end under their HP bars, the picture fills their height, the log takes the rows given back
            let (mut top, mut bottom) = (f32::MAX, f32::MIN);
            for (parent, bar) in [("Player Display", "Character HP Bar"), ("Enemy Display", "Enemy HP Bar")] {
                let Some((p, px)) = self.named(&menu, mx, parent) else { continue };
                top = top.min(vertical_bounds(px).0);
                if let Some(bg) = self.named(&p, px, bar).and_then(|(b, bx)| self.named(&b, bx, "Background")) {
                    let (t, b) = vertical_bounds(bg.1);
                    bottom = bottom.max(b);
                    // room for the six lines of an enemy with a type, whoever is there: the page keeps its shape between fights
                    if let Some((text, tx)) = self.named(&p, px, "Player") {
                        bottom = bottom.max(vertical_bounds(tx).0 + 6.0 * line_height(&text) + 5.0 + b - t);
                    }
                }
            }
            if bottom > top {
                bottom += 9.0;
                for parent in ["Player Display", "Enemy Display"] {
                    if let Some((p, px)) = self.named(&menu, mx, parent) {
                        self.resize_own(&p, px, vertical(px, top, bottom - top));
                    }
                }
                if let Some((frame, fx)) = self.named(&menu, mx, "Adventure Enemy Frame") {
                    let (t, b) = vertical_bounds(fx);
                    let k = ((bottom - top - 8.0) / (b - t)).min(1.0);
                    self.scale_about(&frame, fx, [left(fx) + width(fx) / 2.0, t], k);
                    let shifted = self.now(&frame, &fx).unwrap_or(fx);
                    let down = (top + 4.0) - vertical_bounds(shifted).0;
                    self.map_rects(&frame, shifted, &|r| { let (t, b) = vertical_bounds(r); vertical(r, t + down, b - t) });
                }
                if let Some((log, lx)) = self.named(&menu, mx, "Adventure Log") {
                    let (lt, lb) = vertical_bounds(lx);
                    let dy = bottom + 2.0 - lt;
                    if dy < 0.0 {
                        // the plates at both ends of its line come up with it
                        let mut bolts = vec![];
                        for (root, rx) in page { self.all_bolts(root, *rx, &mut bolts); }
                        for (bolt, at) in bolts {
                            let (t, b) = vertical_bounds(at);
                            if ((t + b) / 2.0 - lt).abs() < 24.0 { self.rects.insert(id(&bolt).unwrap(), vertical(at, t + dy, b - t)); }
                        }
                        // the whole log comes up (its parts keep their places), then its frame and view reach down again
                        self.map_rects(&log, lx, &|r| { let (t, b) = vertical_bounds(r); vertical(r, t + dy, b - t) });
                        let lx = self.now(&log, &lx).unwrap_or(lx);
                        if let Some((view, vx)) = self.named(&log, lx, "Scroll Rect") {
                            let (vt, vb) = vertical_bounds(vx);
                            self.resize_own(&view, vx, vertical(vx, vt, vb - vt - dy));
                        }
                        self.resize_own(&log, lx, vertical(lx, lt + dy, lb - lt - dy));
                    }
                    if let Some((bar, bx)) = self.named(&log, lx, "Explore Scrollbar") {
                        self.banish(&bar, bx);
                    }
                }
            }
            self.quiet.push("Scroll Rect");
        }
        // Daily Spin: the box with its own bolts around the reward table is not drawn (the page's frame is enough), and no
        // part scrolls: the table's rows are pressed together
        if let Some((menu, mx)) = self.named_in(page, "Daily Spin Menu") {
            let mut boxes = vec![];
            self.named_all(&menu, mx, "Possible Rewards", &mut boxes);
            for (node, _) in boxes.iter().filter(|(n, _)| framed(&go_of(n))) {
                if let Some(key) = id(node) {
                    self.frameless.insert(key);
                }
            }
            self.uniform = true;
            self.no_block = true;
        }
        // 4G's Sellout Shop: the eight page buttons are two blocks of four, either side of the title; a bought item's name
        // does not repeat "BOUGHT!"
        if let (Some((buttons, bx)), Some((_, px))) = (self.named_in(page, "Buttons"), self.named_in(page, "Title Panel")) {
            let mut all: Vec<(Value, Xf)> = children(&buttons).into_iter().filter_map(|n| self.now(&n, &bx).map(|x| (n, x))).collect();
            if all.len() == 8 && self.named(&buttons, bx, "Special 2").is_some() {
                all.sort_by(|a, b| left(a.1).total_cmp(&left(b.1)));
                let (west, east) = all.split_at(4);
                let top = vertical_bounds(px).0 + 14.0;
                let first_row = all.iter().map(|(_, x)| vertical_bounds(*x).0).fold(f32::MAX, f32::min);
                let (lx, rx) = (left(px) + 26.0, left(px) + width(px) - 26.0);
                let west_left = west.iter().map(|(_, x)| left(*x)).fold(f32::MAX, f32::min);
                let east_right = east.iter().map(|(_, x)| left(*x) + width(*x)).fold(f32::MIN, f32::max);
                for (n, x) in west.iter().chain(east.iter()) {
                    let to = if west.iter().any(|(m, _)| crate::unity::same(m, n)) { lx + left(*x) - west_left } else { rx - (east_right - left(*x)) };
                    let dy = top - first_row;
                    self.map_rects(n, *x, &|r| { let (t, b) = vertical_bounds(r); vertical(horizontal(r, r.origin[0] * 0.0 + to + (left(r) - left(*x)), width(r)), t + dy, b - t) });
                }
            }
            // the rows the buttons leave go away, so the title is as tall on every tab
            if let (Some((title, _)), Some((ap_text, ap))) = (self.named_in(page, "Title Panel"), self.named_in(page, "AP Display")) {
                let menu = with_tr(&title, |t| t.parent.clone()).unwrap_or_default();
                let menu_rect = self.laid(vm, &menu);
                let (top, bottom) = vertical_bounds(px);
                let lift = bottom - vertical_bounds(ap).1 - 14.0;
                let below: Vec<_> = children(&title).into_iter().filter_map(|n| self.now(&n, &px).map(|x| (n, x)))
                    .chain(children(&menu).into_iter().filter_map(|n| self.now(&n, &menu_rect).map(|x| (n, x))))
                    .filter(|(_, x)| { let (t, b) = vertical_bounds(*x); self.shown(*x) && (t + b) / 2.0 > bottom - 10.0 }).collect();
                for (n, x) in below {
                    self.slide(&n, x, [0.0, lift]);
                }
                self.resize_own(&title, px, vertical(px, top, bottom - top - lift));
                // the points' line stays clear of the frame line under it
                self.slide(&ap_text, ap, [0.0, 3.0]);
            }
            let mut names = vec![];
            for (root, rx) in page {
                self.named_all(root, *rx, "Item Info", &mut names);
            }
            for (n, _) in names {
                tidy(self, &n, 4);
            }
        }
        // the bag: its title and the two hints beside it, then its cells, all lower than the frame line
        if let Some((bag, bx)) = self.named_in(page, "Inventory Menu").and_then(|(m, mx)| self.named(&m, mx, "Inventory")) {
            for part in children(&bag) {
                let Some(at) = self.now(&part, &bx) else { continue };
                let name = with_go(&go_of(&part), |g| g.name.clone()).unwrap_or_default();
                if vertical_bounds(at).0 < 450.0 {
                    self.slide(&part, at, [0.0, if name == "Inventory" { -9.0 } else { -4.0 }]);
                }
            }
        }
        // Inventory: the bag's 60 cells a page are 15 x 4 (one more column, one row less: the game's own paging stays);
        // equipment and bag cells shrink together if it is still too tall
        if let Some((menu, mx)) = self.named_in(page, "Inventory Menu") {
            // the open Loadouts panel covers the bag; its background goes with its frame line, so the bag is put away
            if let Some((panel, px)) = self.named(&menu, mx, "Loadout Panel").filter(|(_, x)| self.shown(*x)) {
                // its left half (the outfit) starts under the equipment, not on the frame
                for part in children(&panel) {
                    if let Some(at) = self.now(&part, &px).filter(|at| center(*at) < left(px) + width(px) / 2.0 && self.shown(*at)) {
                        self.slide(&part, at, [10.0, 0.0]);
                    }
                }
                if let Some((bag, bx)) = self.named(&menu, mx, "Inventory") {
                    self.banish(&bag, bx);
                }
            } else if let Some((bag, bx)) = self.named(&menu, mx, "Inventory").and_then(|(b, x)| self.named(&b, x, "Inventory")) {
                self.regrid(&bag, bx, 15, [left(mx) + 20.0, left(mx) + width(mx) - 20.0]);
                let bx = self.now(&bag, &bx).unwrap_or(bx);
                let slots: Vec<(Value, Xf)> = children(&bag).into_iter().filter_map(|n| {
                    let at = self.now(&n, &bx)?;
                    (with_go(&go_of(&n), |g| g.active).unwrap_or(false) && self.shown(at)).then_some((n, at))
                }).collect();
                self.grids.push(slots);
            }
        }
        // Rebirth: the two NUMBER boxes are as tall as their two lines and the list starts under its frame, so that the
        // longer list of the Evil and Sadistic difficulties fits as well
        if let Some((panel, px)) = self.named_in(page, "Display Panel").filter(|(p, x)| self.named(p, *x, "Rebirth Info").is_some()) {
            const LIFT: f32 = 16.0;
            for name in ["Current NUMBER", "NUMBER On Rebirth"] {
                if let Some((n, x)) = self.named_in(page, name) {
                    let (t, b) = vertical_bounds(x);
                    self.resize_own(&n, x, vertical(x, t, b - t - LIFT));
                }
            }
            if let Some((arrow, x)) = self.named_in(page, "AttackChange") {
                let (t, _) = vertical_bounds(x);
                self.scale_about(&arrow, x, [center(x), t], 0.8);
            }
            for name in ["Rebirth Info", "Rebirth Values", "Rebirth Difference"] {
                if let Some((n, x)) = self.named(&panel, px, name) {
                    self.slide(&n, x, [0.0, LIFT + 18.0]);
                }
            }
            let (t, b) = vertical_bounds(px);
            self.resize_own(&panel, px, vertical(px, t - LIFT - 8.0, b - t + LIFT + 8.0));
        }
        // the "Your NUMBER will be" line follows the list of bonuses (one blank line), whatever its length
        if let Some((panel, px)) = self.named_in(page, "Display Panel") {
            if let (Some((info, ix)), Some((diff, dx))) = (self.named(&panel, px, "Rebirth Info"), self.named(&panel, px, "Rebirth Difference")) {
                if let Some(real) = self.text_height(vm, &info, ix, 2) {
                    let want = vertical_bounds(ix).0 + real + 16.0;
                    let dy = want - vertical_bounds(dx).0;
                    if dy < 0.0 {
                        self.map_rects(&diff, dx, &|r| { let (t, b) = vertical_bounds(r); vertical(r, t + dy, b - t) });
                    }
                    for node in [&info, &diff] {
                        tidy(self, node, 2);
                    }
                    if let Some((values, _)) = self.named(&panel, px, "Rebirth Values") {
                        tidy(self, &values, 2);
                    }
                }
            }
        }
        // Gold Diggers: nothing scrolls, the totals are one line
        if let Some((menu, mx)) = self.named_in(page, "Gold Diggers Menu") {
            // the totals' box would cover the last line of the diggers above it
            self.frameless.extend(self.named(&menu, mx, "Bottom Panel").and_then(|(n, _)| id(&n)));
            self.no_block = true;
            if let Some((bottom, bx)) = self.named_in(page, "Bottom Panel") {
                if let Some((info, ix)) = self.named(&bottom, bx, "Info Text") {
                    tidy(self, &info, 5);
                    self.text_fit.extend(id(&info));
                    self.rects.extend(id(&info).map(|key| (key, horizontal(ix, left(bx) + 14.0, width(bx) - 28.0))));
                }
            }
            // each digger's last line stays clear of the bottom of its box
            let mut infos = vec![];
            self.named_all(&menu, mx, "Info", &mut infos);
            for (n, x) in infos {
                self.slide(&n, x, [0.0, 4.0]);
            }
            // the first line of an active digger is long: the upgrade button ends above it
            let mut buttons = vec![];
            self.named_all(&menu, mx, "Upgrade Button", &mut buttons);
            for (n, x) in buttons {
                let (t, b) = vertical_bounds(x);
                self.resize_own(&n, x, vertical(x, t, b - t - 9.0));
                if let Some((cost, cx)) = self.named(&n, x, "Cost Info") {
                    self.slide(&cost, cx, [0.0, 6.0]);
                }
            }
        }
        // Fight Boss: the fight's text starts under the player's HP bar, clear of the frame's bolt
        if let Some((menu, mx)) = self.named_in(page, "Boss Menu") {
            if let (Some((_, bar)), Some((list, lx))) = (self.named(&menu, mx, "Player HP"), self.named(&menu, mx, "ScrollRect")) {
                if let Some((text, tx)) = self.named(&list, lx, "Text") {
                    let dx = left(bar) - left(tx);
                    self.map_rects(&text, tx, &|r| horizontal(r, left(r) + dx, width(r) - dx));
                }
            }
        }
        // Info 'n Stuff: the column of buttons stands off the frame line, and the text off the column
        if let Some((menu, mx)) = self.named_in(page, "Info Menu + Controller") {
            if let Some((_, first)) = self.named(&menu, mx, "Achievements") {
                for (button, bx) in self.cells(&menu, mx).into_iter().filter(|(_, bx)| (left(*bx) - left(first)).abs() < 1.0) {
                    self.slide(&button, bx, [10.0, 0.0]);
                }
                if let Some((text, tx)) = self.named(&menu, mx, "Info Text") {
                    self.map_rects(&text, tx, &|r| horizontal(r, left(r) + 16.0, width(r) - 16.0));
                }
            }
        }
        // Info 'n Stuff: when its text page is not the first one, the shop button leaves the middle (it would cover the text)
        // and sits above Achievements, as wide as the other buttons
        if let Some((menu, mx)) = self.named_in(page, "Info Menu + Controller") {
            let first_page = self.named(&menu, mx, "Info Text").is_none_or(|(t, _)| text_of(&t).trim_start().starts_with("Hey Steam"));
            if let (false, Some((shop, sx)), Some((_, fx))) = (first_page, self.named(&menu, mx, "Sellout Shop (console)"), self.named(&menu, mx, "Achievements")) {
                let top = vertical_bounds(fx).0 - 50.0;
                let (l, w) = (left(fx), width(fx));
                self.map_rects(&shop, sx, &|r| { vertical(horizontal(r, l, w), top, 44.0) });
                if let Some((t, _)) = self.named(&shop, sx, "Text") {
                    if let Some(key) = id(&t) {
                        self.relabel.insert(key, "4G's Sellout Shop".to_string());
                    }
                }
            }
        }
        // Bestiary: the list's caption is dropped (the arrows say it); the grid ends with its last row shown (see `repage`)
        if let Some((menu, mx)) = self.named_in(page, "Bestiary Menu") {
            if let Some((grid, gx)) = self.named(&menu, mx, "Bestiary Grid") {
                let bottom = children(&grid).into_iter().filter(|c| with_go(&go_of(c), |g| g.active && !g.port_hidden).unwrap_or(false))
                    .filter_map(|c| self.now(&c, &gx)).map(|x| vertical_bounds(x).1).fold(f32::MIN, f32::max);
                let (t, b) = vertical_bounds(gx);
                if bottom > t && bottom < b {
                    self.resize_own(&grid, gx, vertical(gx, t, bottom - t));
                }
            }
            let mut caption = vec![];
            self.texts_where(&menu, mx, &|t| t.trim() == "Enemy List", &mut caption);
            for (node, at) in caption {
                self.banish(&node, at);
            }
        }
        // Bottomless Pit: the page is a painting, its texts must stay on it
        if self.named_in(page, "Pit Image").is_some() {
            self.uniform = true;
            self.no_block = true;
        }
        // Yggdrasil: the "only use poop on max tier fruit" box moves up to the right of the three page buttons, which gives
        // the rows below back to the fruits
        if let Some((menu, mx)) = self.named_in(page, "Yggdrasil, The World Tree") {
            if let (Some((toggle, tx)), Some((_, px))) = (self.named(&menu, mx, "Use Poop on Max Tier"), self.named(&menu, mx, "Page 3")) {
                let want_left = left(mx) + width(mx) - 14.0 - 245.0;
                let (dx, dy) = (want_left - left(tx), vertical_bounds(px).0 + 2.0 - vertical_bounds(tx).0);
                self.map_rects(&toggle, tx, &|r| { let (t, b) = vertical_bounds(r); vertical(horizontal(r, left(r) + dx, width(r)), t + dy, b - t) });
            }
        }
        // Settings: the PC resolution buttons mean nothing on a console
        if let Some((menu, mx)) = self.named_in(page, "Settings Menu") {
            let mut texts = vec![];
            self.texts_where(&menu, mx, &|t| t.trim() == "Resolutions" || t.trim().split(" * ").count() == 2 && t.trim().split(" * ").all(|n| n.parse::<u32>().is_ok()), &mut texts);
            for (node, at) in texts {
                // a button's label takes the button with it
                let button = with_go(&go_of(&node), |g| g.comps.iter().any(|c| with_comp(c, |c| matches!(&c.k, CK::Sel(_))).unwrap_or(false))).unwrap_or(false);
                if !button {
                    self.banish(&node, at);
                }
            }
            for (node, at) in self.sel_with_text_where(&menu, mx, &|t| t.trim().split(" * ").count() == 2 && t.trim().split(" * ").all(|n| n.parse::<u32>().is_ok())) {
                self.banish(&node, at);
            }
            // what was under them comes up below the column's heading, spaced like the other columns
            for (name, top) in [("Number Display Style", 145.0), ("Themes", 244.0)] {
                if let Some((group, gx)) = self.named(&menu, mx, name) {
                    let Some(first) = self.cells_top(&group, gx) else { continue };
                    self.map_rects(&group, gx, &|r| { let (t, b) = vertical_bounds(r); vertical(r, t + top - first, b - t) });
                }
            }
        }
        // Challenges: no line between the title and the current challenge
        if let Some((menu, mx)) = self.named_in(page, "Challenges Menu") {
            if let Some((info, ix)) = self.named(&menu, mx, "Current Challenge Info") {
                if let Some(key) = id(&info) {
                    self.frameless.insert(key);
                }
                // nor a second one, cut in half, above the list beside the description's frame
                self.frameless.extend(self.named(&menu, mx, "Challenges Panel").and_then(|(n, _)| id(&n)));
                // its fourth line (the objective) needs the room above
                if let Some((text, tx)) = self.named(&info, ix, "Text") {
                    let (top, bottom) = vertical_bounds(tx);
                    self.rects.insert(id(&text).unwrap(), vertical(tx, top - 15.0, bottom - top + 15.0));
                }
            }
            // the description stays clear of its scrollbar
            if let Some((text, tx)) = self.named(&menu, mx, "Challenge Info Text") {
                self.slide(&text, tx, [-4.0, 0.0]);
            }
            for bolt in ["Middle Bolt (2)", "Middle Bolt (3)"] {
                if let Some((node, at)) = self.named(&menu, mx, bolt) {
                    self.banish(&node, at);
                }
            }
        }
        // NGU (energy and magic), Beards, Hacks: no line between the title and what follows
        for name in ["NGU Menu + All NGU", "NGU Menu", "Beard Menu + AllBeardController", "Hacks Menu + HacksController"] {
            if let Some((title, tx)) = self.named_in(page, name).and_then(|(m, mx)| self.named(&m, mx, "Title Panel")) {
                self.drop_line(page, &title, vertical_bounds(tx).1);
            }
        }
        // Spend EXP: the third resource's tab goes at the end of the row of tabs, instead of a row of its own
        if let Some((tabs, bx)) = self.named_in(page, "Exp Menu 1").or_else(|| self.named_in(page, "Res3 Exp Menu")).and_then(|(m, mx)| self.named(&m, mx, "Buttons")) {
            let mut row = self.cells(&tabs, bx);
            row.sort_by(|(_, a), (_, b)| (vertical_bounds(*a).0, left(*a)).partial_cmp(&(vertical_bounds(*b).0, left(*b))).unwrap_or(std::cmp::Ordering::Equal));
            if let ([(_, first), .., _], Some((last, lx))) = (row.as_slice(), row.last().cloned()) {
                let ((top, bottom), wide) = (vertical_bounds(*first), 100.0);
                if vertical_bounds(lx).0 > bottom - 4.0 {
                    let gap = 4.0;
                    let mut x = center(bx) - (row[..row.len() - 1].iter().map(|(_, r)| width(*r) + gap).sum::<f32>() + wide) / 2.0;
                    for (tab, r) in &row[..row.len() - 1] {
                        self.slide(tab, *r, [x - left(*r), 0.0]);
                        x += width(*r) + gap;
                    }
                    self.map_rects(&last, lx, &|r| vertical(horizontal(r, x, wide), top, bottom - top));
                    self.text_fit.extend(children(&last).iter().filter_map(id));
                }
            }
        }
        // Cooking: the ingredients are centred like the dish below them, whose box stays clear of the frame line
        if let Some((menu, mx)) = self.named_in(page, "Cooking Canvas") {
            if let Some((grid, gx)) = self.named(&menu, mx, "Ingredient Grid") {
                if let Some([x0, _, x1, _]) = group_bounds(&self.cells(&grid, gx)) {
                    self.slide(&grid, gx, [center(mx) - (x0 + x1) / 2.0, 0.0]);
                }
            }
            if let Some((dish, dx)) = self.named(&menu, mx, "Dish UI").and_then(|(d, x)| self.named(&d, x, "Pod Frame")) {
                let (t, b) = vertical_bounds(dx);
                self.map_rects(&dish, dx, &|r| r);
                self.rects.extend(id(&dish).map(|k| (k, vertical(dx, t, b - t - FRAME_LINE / 2.0))));
            }
        }
        // Beards: the seven small buttons start under the "Beard Active" box, off the frame line
        if let Some((menu, mx)) = self.named_in(page, "Beard Menu + AllBeardController") {
            if let (Some((_, active)), Some((_, first))) = (self.named(&menu, mx, "Toggle"), self.named(&menu, mx, "Beard 0")) {
                for (button, bx) in (0..7).filter_map(|n| self.named(&menu, mx, &format!("Beard {n}"))).collect::<Vec<_>>() {
                    self.slide(&button, bx, [left(active) - left(first), 0.0]);
                }
            }
        }
        // Beards: the drawing shrinks (square) rather than scroll
        if let Some((image, ix)) = self.named_in(page, "Beard Menu + AllBeardController").and_then(|(m, mx)| self.named(&m, mx, "Beard Image")) {
            self.grids.push(vec![(image, ix)]);
        }
        // Cards: the whole deck is shown, its cards made smaller together, under its page buttons; the mayo table's "Toggle."
        // heading gets the width it needs (one line)
        if let Some((menu, mx)) = self.named_in(page, "Cards Menu") {
            self.quiet.push("Cards Menu");
            self.no_block = true;
            if let Some((deck, dx)) = self.named(&menu, mx, "Deck Slots") {
                let cells = self.cells(&deck, dx);
                if let Some([x0, y0, _, y1]) = group_bounds(&cells) {
                    let k = ((target - EDGE_GAP - y0) / (y1 - y0)).clamp(GRID_MIN, 1.0);
                    self.scale_group(&cells, k);
                    for (cell, at) in cells.iter().filter(|_| k < 1.0) {
                        let mut texts = vec![];
                        self.texts_where(cell, *at, &|_| true, &mut texts);
                        self.text_fit.extend(texts.iter().filter_map(|(text, _)| id(text)));
                    }
                    self.rigid.insert(id(&deck).unwrap());
                    // the page buttons start at the deck's left edge, wherever it is now
                    let edge = group_bounds(&self.cells(&deck, dx)).map_or(x0, |b| b[0]);
                    let buttons = self.sel_with_text_where(&menu, mx, &|t| t.starts_with("Page "));
                    let inset = edge - buttons.iter().map(|(_, bx)| left(*bx)).fold(f32::MAX, f32::min);
                    for (button, bx) in buttons {
                        self.map_rects(&button, bx, &|r| horizontal(r, left(r) + inset, width(r)));
                    }
                }
            }
            if let Some((toggle, tx)) = self.named(&menu, mx, "Toggle") {
                let c = center(tx);
                self.map_rects(&toggle, tx, &|r| horizontal(r, c - 40.0, 80.0));
            }
        }
        // Christmas event and Special Prize: the picture is smaller (same shape), what is under it comes up
        for (menu, picture, below) in [("Holiday Menu", "SANTA", &["Santa Text", "Naughty Button", "Nice Button"][..]), ("Special Prize Menu", "Image", &["Text", "Button", "Button (1)"][..])] {
            let Some((m, mx)) = self.named_in(page, menu) else { continue };
            let Some((img, ix)) = self.named(&m, mx, picture) else { continue };
            let (t, b) = vertical_bounds(ix);
            let k = 0.8;
            self.scale_about(&img, ix, [center(ix), t], k);
            let dy = -(b - t) * (1.0 - k);
            for name in below {
                let Some((n, nx)) = children(&m).into_iter().find_map(|c| {
                    let cx = self.now(&c, &mx)?;
                    with_go(&go_of(&c), |g| g.active && g.name == *name).unwrap_or(false).then_some((c, cx))
                }) else { continue };
                self.map_rects(&n, nx, &|r| { let (t, b) = vertical_bounds(r); vertical(r, t + dy, b - t) });
            }
        }
        // Achievements: the page buttons carry the numbers of their pages, the cells are 13 x 7 (see `repage`)
        if let Some((menu, mx)) = self.named_in(page, "Achievements Menu") {
            if let Some((slots, sx)) = self.named(&menu, mx, "Slots") {
                self.regrid(&slots, sx, 13, [left(mx) + 18.0, left(mx) + width(mx) - 18.0]);
            }
            for (button, label) in [("Page 1", "Page 1"), ("Page 2", "Page 2")] {
                if let Some((b, bx)) = self.named(&menu, mx, button) {
                    if let Some((t, _)) = self.named(&b, bx, "Text") {
                        if let Some(key) = id(&t) {
                            self.relabel.insert(key, label.to_string());
                        }
                    }
                }
            }
        }
        // titles the game puts right against a frame line: a few rows of air above them, what follows comes down as needed
        const TITLES: &[(&str, &[(&str, f32)])] = &[
            ("Current Equipment", &[("Equipment Text", 4.0), ("Equipment Display", 4.0), ("Scrollrect", 4.0), ("Loadouts", -2.0), ("Loadout 1", -2.0), ("Loadout 2", -2.0)]),
            ("Gold Diggers Menu", &[("Digger Slots", 4.0)]),
            ("Bottomless Pit Menu", &[("Title", 6.0)]),
            ("Daily Spin Menu", &[("Title", 5.0)]),
            ("Cooking Canvas", &[("Title", 4.0), ("Ingredient Grid", 4.0), ("Eat Button", -3.0), ("Next Dish Text", -5.0)]),
        ];
        for (menu, parts) in TITLES {
            let Some((menu, mx)) = self.named_in(page, menu) else { continue };
            for (name, down) in *parts {
                if let Some((node, at)) = self.named(&menu, mx, name) {
                    self.slide(&node, at, [0.0, -down]);
                }
            }
        }
        // a digger's name and controls, in its box (its last lines stay at the bottom)
        for pod in 0..4 {
            let Some((pod, px)) = self.named_in(page, &format!("Digger Pod ({pod})")) else { continue };
            for part in children(&pod) {
                if let Some(at) = self.now(&part, &px).filter(|_| !with_go(&go_of(&part), |g| g.name == "Info").unwrap_or(false)) {
                    self.slide(&part, at, [0.0, -4.0]);
                }
            }
        }
        // Misc. Stats: a long boss name on two lines would push every value below it off its label (Stat Breakdowns has the
        // same nodes)
        if let Some((menu, mx)) = self.named_in(page, "Stats Menu") {
            if let Some((labels, lx)) = self.named(&menu, mx, "Stat Breakdown Text").filter(|(t, _)| text_of(t).contains("Highest Boss")) {
                self.slide(&labels, lx, [-40.0, 0.0]);
                if let Some((values, vx)) = self.named(&menu, mx, "Stat Value Text") {
                    self.map_rects(&values, vx, &|r| horizontal(r, left(r) - 70.0, width(r) + 145.0));
                }
            }
        }
        // Learn: a tab's title leaves the buttons above it
        if let Some((menu, mx)) = self.named_in(page, "How To Play Menu") {
            if let Some((title, tx)) = self.named(&menu, mx, "Title Text") {
                self.slide(&title, tx, [0.0, -4.0]);
            }
            // the game sizes this centred text for its own narrower page: at the page's width it takes fewer lines
            if let Some((text, tx)) = self.named(&menu, mx, "Info Text") {
                if let Some(h) = self.text_height(vm, &text, tx, 0) {
                    self.map_rects(&text, tx, &|r| vertical(r, vertical_bounds(r).0, h));
                }
            }
        }
        // the headings of the settings' columns
        if let Some((menu, mx)) = self.named_in(page, "Settings Menu") {
            // this label is as wide as its column: it takes two lines, like its neighbours
            if let Some((text, tx)) = self.named(&menu, mx, "Autoboost Recycled").and_then(|(group, gx)| self.named(&group, gx, "Tooltips Text")) {
                self.map_rects(&text, tx, &|r| horizontal(r, left(r) + 15.0, width(r) - 30.0));
            }
            for column in children(&menu) {
                let Some(cx) = self.now(&column, &mx).filter(|x| framed(&go_of(&column)) && x.h > 300.0) else { continue };
                let mut texts = vec![];
                self.texts_where(&column, cx, &|_| true, &mut texts);
                for (heading, at) in texts.into_iter().filter(|(_, at)| vertical_bounds(*at).0 < vertical_bounds(cx).0 + 12.0) {
                    self.slide(&heading, at, [0.0, -1.5]);
                }
            }
        }
        // every cell grid may shrink (before anything scrolls) when its page does not fit
        for name in ["Slots", "Bestiary Grid"] {
            let mut found = vec![];
            for (root, rx) in page {
                self.named_all(root, *rx, name, &mut found);
            }
            for (grid, gx) in found {
                let cells = self.cells(&grid, gx);
                if cells.len() >= 8 {
                    self.grids.push(cells);
                }
            }
        }
    }

    /// Debug (NGU_TREE): the visible nodes of a page with their rows (y down), x range and what they hold.
    fn dump_tree(&self, tr: &Value, x: Xf, depth: usize) {
        let go = go_of(tr);
        let Some((name, comps)) = with_go(&go, |g| (g.active && !g.port_hidden).then(|| (g.name.clone(), g.comps.clone()))).flatten() else { return };
        let (t, b) = vertical_bounds(x);
        let mut kinds = String::new();
        for c in &comps {
            with_comp(c, |k| {
                if !k.enabled { return; }
                match &k.k {
                    CK::Text(tx) => kinds += &format!(" T{:?}", tx.text.chars().take(22).collect::<String>()),
                    CK::Sel(s) if s.kind == SelKind::Scrollbar => kinds += " BAR",
                    CK::Sel(_) => kinds += " SEL",
                    CK::Image(i) if i.typ == 1 => kinds += " FRAME",
                    CK::Image(_) | CK::RawImage(_) => kinds += " IMG",
                    CK::ScrollRect { .. } => kinds += " SCROLL",
                    CK::Layout { kind, .. } => kinds += &format!(" {kind}"),
                    _ => {}
                }
            });
        }
        if x.w * x.scale[0].abs() > 0.5 || b - t > 0.5 {
            eprintln!("[tree] {}{} y{:.0}-{:.0} x{:.0}+{:.0}{}", " ".repeat(depth), name, t, b, left(x), width(x), kinds);
        }
        for ch in children(tr) {
            if let Some(cx) = self.now(&ch, &x) {
                self.dump_tree(&ch, cx, depth + 1);
            }
        }
    }

    fn prepare_story(&mut self, screen: &Value, at: Xf) {
        let screen_go = go_of(screen);
        let name = with_go(&screen_go, |g| g.name.clone()).unwrap_or_default();
        let screen_width = width(at);
        let width = screen_width.min(1060.0);
        let left = left(at) + (screen_width - width) / 2.0;
        if name == "Start Panel" {
            let text = crate::save_slots::tr(&crate::save_slots::child(&screen_go, "Text"));
            if let Some(x) = self.now(&text, &at) {
                self.rects.insert(id(&text).unwrap(), horizontal(x, left + width * 0.1, width * 0.8));
            }
        } else if name.starts_with("End Panel") {
            let spot_go = crate::save_slots::child(&screen_go, "Ui Spot");
            let spot = crate::save_slots::tr(&spot_go);
            let art = crate::save_slots::tr(&crate::save_slots::child(&spot_go, "Final Boss Frame"));
            let text = crate::save_slots::tr(&crate::save_slots::child(&spot_go, "Text"));
            let button = crate::save_slots::tr(&crate::save_slots::child(&screen_go, "Button"));
            let Some(spot_rect) = self.now(&spot, &at) else { return };
            let (Some(art_rect), Some(text_rect), Some(button_rect)) =
                (self.now(&art, &spot_rect), self.now(&text, &spot_rect), self.now(&button, &at))
            else { return };
            let inset = 14.0;
            let art_width = width * 0.34;
            let split = left + 2.0 * inset + art_width;
            self.place(&art, art_rect, horizontal(art_rect, left + inset, art_width), Area::Scale);
            let (art_top, _) = vertical_bounds(art_rect);
            let scale = art_width / (art_rect.w * art_rect.scale[0].abs());
            let resized = self.now(&art, &spot_rect).unwrap_or(art_rect);
            self.remap(&art, resized, &|y| art_top + (y - art_top) * scale, 0.0);
            let button_width = button_rect.w * button_rect.scale[0].abs();
            self.place(&button, button_rect, horizontal(button_rect, left + inset + (art_width - button_width) / 2.0, button_width), Area::Fixed);
            let text_width = left + width - split - inset;
            self.rects.insert(id(&text).unwrap(), horizontal(text_rect, split, text_width));
            self.text_fit.extend(id(&text));
        }
    }

    /// Current presented rectangle of a node (laid out this pass, else from its parent).
    fn now(&self, tr: &Value, parent: &Xf) -> Option<Xf> {
        self.rects.get(&id(tr)?).copied().or_else(|| child_rect(parent, tr))
    }

    fn pan(&mut self, key: usize, extra: f32) -> f32 {
        let p = self.pans.entry(key).or_insert(0.0);
        *p = p.clamp(0.0, extra);
        *p
    }

    #[allow(clippy::too_many_arguments)]
    fn region(&mut self, key: usize, owner: usize, view: [f32; 4], extra: f32, native: Value, native_range: f32, native_off: f32, bar: [f32; 4], content: f32) {
        if extra + native_range <= 0.01 {
            return;
        }
        if std::env::var_os("NGU_CONSOLE_DEBUG").is_some() {
            eprintln!("[fit] region view {view:?} extra {extra:.0} native {native_range:.0} bar {bar:?}");
        }
        if bar[3] > bar[1] {
            self.regions.push(ScrollRegion { key, owner, view, extra, native, native_range, native_off, track: bar, content: content.max(1.0), from_end: false });
        }
    }

    /// Settings columns are independent: a button in one column does not occupy a blank row in its neighbours.
    fn fit_settings_columns(&mut self, vm: &Vm, page: &[(Value, Xf)], target: f32) -> bool {
        let Some((menu, x)) = page.iter().find_map(|(root, rect)| {
            std::iter::once((root.clone(), *rect))
                .chain(children(root).into_iter().filter_map(|child| self.now(&child, rect).map(|at| (child, at))))
                .find(|(node, at)| self.shown(*at) && with_go(&go_of(node), |g| {
                    g.active && !g.port_hidden && g.name == "Settings Menu"
                }) == Some(true))
        }) else { return false };
        let overflow = 600.0 - target;
        let mut columns = FxMap::default();
        for child in children(&menu) {
            if !with_go(&go_of(&child), |g| g.active && !g.port_hidden &&
                (g.name.starts_with("Settings Panel ") || g.name == "Augment Settings 1")).unwrap_or(false) {
                continue;
            }
            let Some(at) = self.now(&child, &x) else { return false };
            let (top, bottom) = vertical_bounds(at);
            let mut solid = Vec::new();
            let mut lists = Vec::new();
            self.rows_of(vm, &child, at, &FxMap::default(), &mut solid, &mut lists);
            if bottom - top <= overflow {
                return false;
            }
            let runs = row_runs([top, bottom], &solid, &lists);
            let mut sizes: Vec<_> = runs.iter().map(|(_, a, b)| b - a).collect();
            let mut remaining = overflow;
            trim_rows(&runs, &mut sizes, &vec![0.0; runs.len()], &vec![0; runs.len()], false, &mut remaining, [top, bottom], SETTINGS_EDGE_GAP);
            if remaining > 0.01 {
                let available = bottom - top - overflow + remaining;
                if remaining > available * SQUEEZE {
                    return false;
                }
                let ratio = (available - remaining) / available;
                sizes.iter_mut().for_each(|size| *size *= ratio);
            }
            let map = row_map(&runs, &sizes, top, top);
            columns.insert(id(&child).unwrap(), map);
        }
        if columns.len() != 4 {
            return false;
        }
        let (top, bottom) = vertical_bounds(x);
        self.rects.insert(id(&menu).unwrap(), vertical(x, top, bottom - top - overflow));
        for child in children(&menu) {
            if let Some(at) = self.now(&child, &x) {
                if let Some(map) = id(&child).and_then(|key| columns.get(&key)) {
                    self.remap_fit(&child, at, &|y| piecewise(y, map), &FxMap::default(), 0.0);
                }
            }
        }
        true
    }

    /// Fits the static layout first and hands any scrolling to a single authored block. `squash`: what still does not fit
    /// is shrunk to the rows shown (the player column, whose buttons must all stay on screen) instead of scrolling.
    fn fit(&mut self, vm: &Vm, parts: &[(Value, Xf)], target: f32, views: &FxMap<usize, Value>, allow_scroll: bool, _squash: bool) {
        let block = (allow_scroll && !self.no_block).then(|| self.scroll_block(vm, parts, views, target)).flatten();
        let chosen: FxMap<_, _> = block.iter().map(|block| {
            let key = id(&block.node).unwrap();
            self.holder.insert(key, block.original);
            self.rects.insert(key, block.rect);
            (key, views.get(&key).cloned().unwrap_or_default())
        }).collect();
        let (mut solid, mut lists) = (vec![], vec![]);
        self.frame_edges.borrow_mut().clear();
        for (tr, x) in parts {
            self.rows_of(vm, tr, *x, &chosen, &mut solid, &mut lists);
        }
        let mut runs = row_runs([0.0, 600.0], &solid, &lists);
        // early in the game the input strip has one or two rows only: the line under it keeps its place against the page's
        // title, the empty rows above it go first
        let strip_line = |e: f32| e > 60.0 && e < 100.0 && runs.iter().any(|r| r.0 == RowKind::Gap && r.1 < 60.0 && e - r.1 > 20.0 && e + FRAME_LINE < r.2);
        let line = self.frame_edges.borrow().iter().copied().filter(|e| strip_line(*e)).reduce(f32::max);
        if let Some(line) = line {
            self.frame_edges.borrow_mut().retain(|e| (e - line).abs() > 12.0);
            solid.push((line - FRAME_LINE / 2.0, line + FRAME_LINE / 2.0));
            runs = row_runs([0.0, 600.0], &solid, &lists);
        }
        let floors = list_floors(&runs, &lists);
        let borders = border_gaps(&runs, &self.frame_edges.borrow());
        let mut need = (600.0 - target).max(0.0);
        let mut size: Vec<f32> = runs.iter().map(|r| r.2 - r.1).collect();
        if self.uniform {
            let k = target / 600.0;
            size.iter_mut().for_each(|s| *s *= k);
            need = 0.0;
        }
        if self.console_modal && allow_scroll {
            // the time away: its two texts scroll anyway, they give the rows and the titles keep the game's own margins
            // (and a half line more: the first page of the news ends on a whole line)
            need += 8.0;
            trim_rows(&runs, &mut size, &floors, &borders, true, &mut need, [0.0, 600.0], EDGE_GAP);
            if let Some(under) = (1..size.len()).rev().find(|i| runs[i - 1].0 == RowKind::List && runs[*i].0 == RowKind::Gap) {
                size[under] += 8.0;
            }
        }
        trim_rows(&runs, &mut size, &floors, &borders, false, &mut need, [0.0, 600.0], EDGE_GAP);
        if need > 0.01 && need <= 2.0 * EDGE_GAP {
            // a few pixels short: the margins at the frame edges give some up, and the rows are pressed together by what is
            // still missing (a few hundredths), before anything scrolls or touches the frame line
            trim_rows(&runs, &mut size, &floors, &borders, false, &mut need, [0.0, 600.0], FRAME_LINE + 2.0);
            press_rows(&runs, &mut size, &mut need);
        }
        if need > 0.01 && self.grid_pending && !self.grids.is_empty() {
            // cells are made smaller (together, as a whole row of squares) before anything scrolls: the game's lists keep
            // every item, and the touch targets keep their proportions
            // the rows the groups span together (groups side by side or stacked count for what they cover once)
            let mut spans: Vec<(f32, f32)> = self.grids.iter().filter_map(|group| group_bounds(group).map(|b| (b[1], b[3]))).collect();
            spans.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut rows = 0.0;
            let mut reach = f32::MIN;
            for (a, b) in spans {
                rows += (b - a.max(reach)).max(0.0);
                reach = reach.max(b);
            }
            let k = ((rows - need - 6.0) / rows.max(1.0)).clamp(GRID_MIN, 1.0);
            self.grid_pending = false;
            if std::env::var_os("NGU_CONSOLE_DEBUG").is_some() {
                eprintln!("[fit] grids {} rows {rows:.0} need {need:.0} k {k:.2}", self.grids.len());
            }
            if k < 0.999 {
                for group in self.grids.clone() {
                    self.scale_group(&group, k);
                }
                return self.fit(vm, parts, target, views, allow_scroll, _squash);
            }
        }
        trim_rows(&runs, &mut size, &floors, &borders, true, &mut need, [0.0, 600.0], EDGE_GAP);
        let total: f32 = size.iter().sum();
        // what still does not fit once the gaps and the scroll views are trimmed: the page is never scrolled as a whole
        // (frames and bolts stay put), so the rows are pressed together as a last resort
        if need > 0.01 {
            if std::env::var_os("NGU_CONSOLE_DEBUG").is_some() {
                eprintln!("[fit] PRESSED: {need:.0} rows short");
            }
            let k = target / total.max(1.0);
            size.iter_mut().for_each(|s| *s *= k);
        }
        let total: f32 = size.iter().sum();
        let pressed = need > 0.01;
        let map = line_margins(row_map(&runs, &size, 0.0, 0.0), &runs, &self.frame_edges.borrow());
        if std::env::var_os("NGU_CONSOLE_DEBUG").is_some() {
            eprintln!("[fit] target {target} remaining {need} total {total} runs {:?} map {:?}", runs.iter().zip(&size).map(|(r, s)| (r.0, r.1 as i32, r.2 as i32, *s as i32)).collect::<Vec<_>>(), map);
        }
        let f = move |y: f32| piecewise(y, &map);
        // scroll views: shortened, their contents slide under them
        let (mut inner, mut added) = (FxMap::default(), FxMap::default());
        let rows = block.as_ref().and_then(|block| block.rows);
        for list in &lists {
            let k = id(&list.tr).unwrap_or(0);
            let shown = f(list.bottom) - f(list.top);
            let extra = (list.real.min(list.bottom - list.top) - shown).max(0.0);
            let beyond = (list.full - (list.bottom - list.top)).max(0.0);
            let range = chosen.get(&k).map_or(0.0, |comp| native_scroll(vm, comp).0.min(beyond));
            // the rows the game's own scroll stops short of (a bottom line and its margin) are scrolled here
            let foot = if range > 0.01 { (beyond - range).min(3.0 * FRAME_LINE) } else { 0.0 };
            let head = if extra + range > 0.01 { list.head } else { 0.0 };
            added.insert(k, head + foot);
            inner.insert(k, (self.pan(k, extra + head + foot) - head, rows));
        }
        let edges = if pressed { 0.0 } else { 60.0 };
        let followed: Vec<(Value, Xf)> = self.follow.iter().filter_map(|name| self.named_in(parts, name)).collect();
        for (tr, x) in parts {
            self.remap_fit(tr, *x, &f, &inner, edges);
        }
        if let (Some(list), true) = (lists.first().filter(|_| block.is_some()), !self.follow.is_empty()) {
            // what belongs to the scrolled content slides with it (as rigidly as the content), and is put away once it
            // leaves the shown part
            let pan = id(&list.tr).and_then(|k| inner.get(&k)).map_or(0.0, |p| p.0);
            let (shown_top, shown_bottom) = (f(list.top), f(list.bottom));
            let dy = shown_top - list.top - pan;
            if std::env::var_os("NGU_CONSOLE_DEBUG").is_some() {
                eprintln!("[fit] follow {} dy {dy:.1} shown {shown_top:.1}-{shown_bottom:.1}", followed.len());
            }
            for (node, at) in followed {
                let (t, b) = vertical_bounds(at);
                self.forget(&node);
                if t + dy < shown_top || b + dy > shown_bottom {
                    self.banish(&node, at);
                } else {
                    self.map_rects(&node, at, &|r| { let (t, b) = vertical_bounds(r); vertical(r, t + dy, b - t) });
                }
            }
        }
        for ListSpan { tr: vp, top: a, bottom: b, real, full, .. } in lists {
            let k = id(&vp).unwrap_or(0);
            let (t, e) = (f(a), f(b));
            if with_go(&go_of(&vp), |g| self.quiet.contains(&g.name.as_str())).unwrap_or(false) && self.fit_log(vm, &vp, t, e) {
                continue;
            }
            let extra = (real.min(b - a) - (e - t)).max(0.0);
            let Some(x) = self.rects.get(&k).copied() else { continue };
            let (x0, x1) = (left(x), left(x) + width(x));
            let comp = chosen.get(&k).cloned().unwrap_or_default();
            let (range, off) = native_scroll(vm, &comp);
            // what the game's content makes scrollable beyond what it really holds (blank rows) is not scrolled
            let range = range.min((full - (b - a)).max(0.0));
            if full > 0.0 && extra + range > 0.01 {
                let added = added.get(&k).copied().unwrap_or(0.0);
                let extra = extra + added;
                let has_frame = framed(&go_of(&vp));
                let header = block.as_ref().map_or(0.0, |block| block.header);
                let start = t + header;
                let (bar, clip) = if self.console_modal {
                    // story screens (welcome back...): the bar stays inside the text zone, as the maintainer approved it
                    let inset = if has_frame { 5.0 } else { 0.0 };
                    let clearance = if has_frame { 18.0 } else { 8.0 };
                    let bar_right = (x1 - clearance).min(self.width() - 14.0);
                    let bar = [bar_right - 10.0, (start + 4.0).max(t + clearance), bar_right, e - clearance];
                    (bar, [x0, start, bar[0] - 2.0, e - inset])
                } else {
                    // the scrolled part ends at the frame's inner edge; its bar sits in the frame line, at the far right
                    let inset = if has_frame { FRAME_LINE } else { 0.0 };
                    // (without a frame the text goes to the edge: the bar moves off it; so does it when the frame only cuts
                    // the text and is not drawn, as long as it stays off the page's own frame)
                    let drawn = !with_go(&go_of(&vp), |g| g.comps.iter().any(|c| with_comp(c, |c| c.enabled && matches!(c.k, CK::Mask { show_graphic: false })).unwrap_or(false))).unwrap_or(false);
                    let bar_right = (x1 + if !has_frame { 12.0 } else if drawn { -2.0 } else { (self.width() - 16.0 - x1).clamp(-2.0, 5.0) }).min(self.width() - 3.0);
                    let bar = [bar_right - 8.0, (start + 4.0).max(t + 14.0), bar_right, e - 14.0];
                    // only the top and bottom take the frame's inset: the game's own texts start at the viewport's left edge
                    (bar, [x0, start.max(t + inset), (x1 - inset).min(self.width() - inset), e - inset])
                };
                let inset = if has_frame { if self.console_modal { 5.0 } else { 8.0 } } else { 0.0 };
                let bar = if with_go(&go_of(&vp), |g| self.quiet.contains(&g.name.as_str())).unwrap_or(false) { [-100.0, 0.0, -90.0, 10.0] } else { bar };
                self.reserve_scrollbar_gutter(&vp, x, rows, clip[0], clip[2]);
                self.clips.insert(k, ScrollClip { bounds: clip, rows });
                self.region(k, k, clip, extra, comp, range, off, bar, real.min(b - a) + range + added - header - inset);
            }
        }
        // Inventory: the bag is the page's block, and a long list of equipment bonuses scrolls beside it like in the game
        // (the MacGuffins and the daycare open over the equipment: only the list in sight scrolls; closed panels wait outside, one just below the page)
        let open = BONUS_LISTS.iter().find_map(|(panel, view, text)| {
            let (n, x) = self.named_in(parts, panel).filter(|(_, x)| left(*x) > 0.0 && vertical_bounds(*x).0.abs() < 50.0)?;
            Some(self.named(&n, x, view).map(|(v, x)| (v, x, *text)))
        }).flatten();
        if let Some((view, x, text)) = open.filter(|(view, ..)| allow_scroll && !self.regions.iter().any(|r| Some(r.key) == id(view))) {
            let k = id(&view).unwrap_or(0);
            if let (Some(comp), Some((_, full))) = (views.get(&k), self.content_rows(vm, &view, x, views)) {
                let (range, off) = native_scroll(vm, comp);
                let (top, bottom) = vertical_bounds(x);
                // it stops on a whole line
                let text = self.named(&view, x, text).map(|(text, _)| text).unwrap_or_default();
                let line = line_height(&text).max(1.0);
                // a text that scrolls keeps its size
                self.text_fit.remove(&id(&text).unwrap_or(0));
                let hidden = ((full - (bottom - top)).max(0.0) / line).ceil() * line;
                let right = self.width() - 3.0;
                let view = [left(x), top, left(x) + width(x), bottom];
                self.region(k, k, view, 0.0, comp.clone(), range.min(hidden), off, [right - 8.0, top, right, bottom - 10.0], full);
            }
        }
    }

    /// The time away: the list of gains scrolls beside the news, like in the game, down to its last line.
    fn offline_gains(&mut self, vm: &Vm, screen: &Value, views: &FxMap<usize, Value>) {
        let Some(at) = id(screen).and_then(|k| self.rects.get(&k).copied()) else { return };
        let Some((panel, px)) = self.named(screen, at, "OfflinePanel") else { return };
        let Some((view, x)) = self.named(&panel, px, "ScrollRect") else { return };
        let Some((text, tx)) = self.named(&view, x, "OfflineProgressText") else { return };
        let (Some(k), Some(key)) = (id(&view), id(&text)) else { return };
        let (Some(comp), Some(full)) = (views.get(&k), self.text_height(vm, &text, tx, 0)) else { return };
        // it shows whole lines, at the size of the news
        self.text_fit.remove(&key);
        let line = line_height(&text).max(1.0);
        let (top, bottom) = vertical_bounds(x);
        let shown = ((bottom - top) / line).floor() * line;
        let hidden = ((full - shown).max(0.0) / line).ceil() * line;
        let (range, off) = native_scroll(vm, comp);
        let range = range.min(hidden);
        let pan = self.pan(k, hidden - range);
        self.resize_own(&view, x, vertical(x, top, shown));
        self.rects.insert(key, vertical(tx, top - off - pan, full + line));
        let right = self.width() - 3.0;
        self.region(k, k, [left(x), top, left(x) + width(x), top + shown], hidden - range, comp.clone(), range, off, [right - 8.0, top, right, top + shown], full);
    }

    /// A log (the adventure's) shows its last lines, whole ones only; the stick goes back up through the older ones.
    fn fit_log(&mut self, vm: &Vm, view: &Value, top: f32, bottom: f32) -> bool {
        let Some(x) = id(view).and_then(|k| self.rects.get(&k).copied()) else { return false };
        let Some((log, lx)) = self.named(view, x, "Log Text") else { return false };
        let (Some(height), line) = (self.text_height(vm, &log, lx, 1), line_height(&log)) else { return false };
        if line < 1.0 { return false; }
        // on screen a line is a whole number of pixels
        let (height, line) = ((height / line).round() * line.round(), line.round());
        let end = bottom - FRAME_LINE - 4.0;
        let shown = ((end - top - 2.0) / line).floor() * line;
        let key = id(view).unwrap_or(0);
        let extra = (height - shown).max(0.0);
        let back = (self.pan(key, extra) / line).round() * line;
        let by = end - shown - extra + back - vertical_bounds(lx).0;
        self.slide(&log, lx, [0.0, -by]);
        // (the tails of the line above stay hidden)
        let clip = [left(x), end - shown + 2.0, left(x) + width(x) - FRAME_LINE, end];
        self.clips.insert(key, ScrollClip { bounds: clip, rows: None });
        self.region(key, key, clip, extra, Value::Null, 0.0, 0.0, [-100.0, 0.0, -90.0, 10.0], height);
        if let Some(region) = self.regions.last_mut().filter(|r| r.key == key) {
            region.from_end = true;
        }
        true
    }

    fn reserve_scrollbar_gutter(&mut self, block: &Value, at: Xf, rows: Option<&str>, left_edge: f32, right_edge: f32) {
        let Some(content) = self.bounds_of_children(block, at, rows) else { return };
        let content_left = left(content).max(left_edge);
        let content_right = left(content) + width(content);
        if content_right <= right_edge || content_left >= right_edge { return; }
        let scale = (right_edge - content_left) / (content_right - content_left);
        let map = |rect: Xf| {
            let l = content_left + (left(rect) - content_left) * scale;
            horizontal(rect, l, width(rect) * scale)
        };
        for child in children(block) {
            if scrolls_with_block(&go_of(&child), rows) {
                if let Some(rect) = self.now(&child, &at) {
                    self.map_rects(&child, rect, &map);
                }
            }
        }
    }

    fn scroll_block(&self, vm: &Vm, parts: &[(Value, Xf)], views: &FxMap<usize, Value>, target: f32) -> Option<ScrollBlock> {
        // These grids are plain Unity containers, so identify them by their authored parent and name.
        const BLOCKS: &[(&str, &str)] = &[
            ("Inventory", "Inventory"),
            ("Wishes Menu", "Slots"),
            ("Achievements Menu", "Slots"),
        ];
        let mut stack: Vec<_> = parts.iter().map(|(tr, x)| (tr.clone(), *x, String::new())).collect();
        let mut best = None;
        while let Some((node, at, parent)) = stack.pop() {
            let go = go_of(&node);
            let Some(name) = with_go(&go, |g| (g.active && !g.port_hidden).then(|| g.name.clone())).flatten() else {
                continue;
            };
            if !visible(at) {
                continue;
            }
            let rows: Option<&'static str> = None;
            // Basic Training: attack and defense skills scroll together, inside the frame that holds them
            let training = parent == "Train Attack Menu + Scripts" && name == "Contents";
            let named = training || BLOCKS.contains(&(parent.as_str(), name.as_str()));
            // The bag holder has a placeholder rectangle. Its slot grid defines the actual viewport.
            let original = at;
            let at = if named && !training {
                self.bounds_of_children(&node, at, None).unwrap_or(at)
            } else { at };
            let (top, bottom) = vertical_bounds(at);
            let h = bottom - top;
            // a game scroll view whose contents already fit (a story text of a few lines) is not shortened into a scroll
            // (the inventory's bonuses scroll beside the bag, see `BONUS_LISTS`)
            let native = !bonus_list(&node) && views.get(&id(&node).unwrap_or(0)).is_some_and(|comp| native_scroll(vm, comp).0 > 1.0);
            let priority = if named && target < 599.5 { 3 }
                else if native { 2 }
                else if target < 599.5 && top >= 125.0 && (180.0..400.0).contains(&h) && width(at) >= 140.0
                    && framed(&go) { 1 } else { 0 };
            if priority != 0 && h > LIST_MIN && !children(&node).is_empty() {
                let score = (priority, h * width(at));
                if best.as_ref().is_none_or(|(old, _)| score > *old) {
                    let header = rows.and_then(|prefix| self.bounds_of_children(&node, at, Some(prefix)))
                        .map_or(0.0, |first| (vertical_bounds(first).0 - top).max(0.0));
                    best = Some((score, ScrollBlock { node: node.clone(), rect: at, original, rows, header }));
                }
            }
            if !native || name == "Train Attack Menu + Scripts" {
                for child in children(&node) {
                    if let Some(rect) = self.now(&child, &at) {
                        stack.push((child, rect, name.clone()));
                    }
                }
            }
        }
        best.map(|(_, node)| node)
    }

    fn bounds_of_children(&self, node: &Value, at: Xf, rows: Option<&str>) -> Option<Xf> {
        let mut rects = children(node).into_iter().filter_map(|child| {
            let go = go_of(&child);
            with_go(&go, |g| g.active && !g.port_hidden).filter(|visible| *visible)?;
            if !scrolls_with_block(&go, rows) { return None; }
            self.now(&child, &at)
        });
        let first = rects.next()?;
        let (top, bottom) = vertical_bounds(first);
        let [x0, y0, x1, y1] = rects.fold([left(first), top, left(first) + width(first), bottom], |[l, t, r, b], x| {
            let (top, bottom) = vertical_bounds(x);
            [l.min(left(x)), t.min(top), r.max(left(x) + width(x)), b.max(bottom)]
        });
        Some(vertical(horizontal(at, x0, x1 - x0), y0, y1 - y0))
    }

    /// Rows taken by visible content (texts, controls, pictures) and by the scroll views the game shows, below `tr`.
    /// Texts count for their real lines, not for the rectangle the scene authored (a 95-row box for three lines).
    /// A scroll view carries the rows its content really takes (`real`).
    fn rows_of(&self, vm: &Vm, tr: &Value, x: Xf, views: &FxMap<usize, Value>, solid: &mut Vec<(f32, f32)>, lists: &mut Vec<ListSpan>) {
        if self.rigid.contains(&id(tr).unwrap_or(0)) { return; }
        let go = go_of(tr);
        let Some(comps) = with_go(&go, |g| (g.active && !g.port_hidden).then(|| g.comps.clone())).flatten() else { return };
        let h = x.h * x.scale[1].abs();
        let top = 600.0 - (x.origin[1] + (1.0 - x.pivot[1]) * h);
        let (l, w) = (left(x), width(x));
        if (top >= 600.0 && !self.unclipped.get()) || top + h <= 0.0 || l >= self.width() || l + w <= 0.0 {
            return;
        }
        if views.contains_key(&id(tr).unwrap_or(0)) && h > LIST_MIN {
            // (one that shows nothing yet keeps its place, without a bar)
            let (first, full) = self.content_rows(vm, tr, x, views).unwrap_or((0.0, if self.console_modal { h } else { 0.0 }));
            let head = if framed(&go) && !self.console_modal { (FRAME_LINE + 2.0 - first).clamp(0.0, FRAME_LINE + 2.0) } else { 0.0 };
            let real = if full > 0.0 { full.min(h) } else { h };
            if std::env::var_os("NGU_CONSOLE_DEBUG").is_some() {
                eprintln!("[fit] list {} {:.0}-{:.0} real {real:.0}", with_go(&go, |g| g.name.clone()).unwrap_or_default(), top, top + h);
            }
            lists.push(ListSpan { tr: tr.clone(), top, bottom: top + h, real, full, head });
            return;
        }
        // these bonuses scroll in their own box: what it hides does not press the bag
        if bonus_list(tr) {
            solid.push((top, top + h));
            return;
        }
        let mut content = false;
        let mut text = None;
        let mut slider = false;
        for c in &comps {
            let stop = with_comp(c, |k| {
                if !k.enabled {
                    return false;
                }
                match &k.k {
                    CK::Text(t) => if !t.text.trim().is_empty() { content = true; text = Some((c.clone(), t.align)); },
                    CK::Sel(s) if s.kind == SelKind::Scrollbar => return true,
                    // a slider's own rectangle is a hit area: what it shows is its background
                    CK::Sel(s) if s.kind == SelKind::Slider => slider = true,
                    CK::Sel(_) => { content = true; text = None; }
                    CK::Image(i) | CK::RawImage(i) => if i.typ != 1 && i.color[3] > 0.01 && w > 0.5 && h > 0.5 { content = true; text = None; },
                    _ => {}
                }
                false
            }).unwrap_or(false);
            if stop {
                return;
            }
        }
        if slider {
            if let Some(bg) = children(tr).into_iter().find(|n| with_go(&go_of(n), |g| g.name == "Background").unwrap_or(false)) {
                if let Some(bx) = self.now(&bg, &x) {
                    let (bt, bb) = vertical_bounds(bx);
                    solid.push((bt - PAD, bb + PAD));
                }
            }
        }
        // the bolts on the frame lines are decoration centred on them: they follow their line and never hold rows apart
        if frame_corner(&go) {
            content = false;
        }
        if h > 40.0 && w > 80.0 && framed(&go) {
            let mut edges = self.frame_edges.borrow_mut();
            edges.push(top + FRAME_LINE / 2.0);
            edges.push(top + h - FRAME_LINE / 2.0);
        }
        if content {
            let (mut a, mut b) = (top, top + h);
            if let Some((comp, align)) = &text {
                // a lone text takes its real lines, placed as its anchor puts them in the rectangle
                let drawn = id(tr).and_then(|k| self.tidy.get(&k).copied());
                if let Some(real) = self.measure(vm, comp, w, drawn.unwrap_or(1)) {
                    if real + 1.0 < h {
                        let block = if drawn.is_none() && *align >= 3 { self.measure(vm, comp, w, 0).unwrap_or(real) } else { real };
                        a = top + text_offset(h, block, *align);
                        b = a + real;
                    }
                }
            }
            if b - a >= 560.0 && (text.is_none() || !self.unclipped.get() || self.console_modal) {
                // a picture or a frame as tall as the page is not content to keep rows for (a long text to scroll is; the
                // time away window's bar stays as the maintainer validated it)
                return self.rows_children(vm, tr, x, views, solid, lists);
            }
            if std::env::var_os("NGU_CONSOLE_DEBUG").is_some() && h > 60.0 {
                eprintln!("[fit] solid {:.0}-{:.0} {}", a, b, with_go(&go, |g| g.name.clone()).unwrap_or_default());
            }
            solid.push((a - PAD, b + PAD));
            if text.is_some() && b - a > 30.0 {
                // the first line of a long text is a row of its own (`content_rows` takes a tall solid for a backdrop)
                solid.push((a - PAD, a + 20.0));
            }
        }
        self.rows_children(vm, tr, x, views, solid, lists);
    }

    fn rows_children(&self, vm: &Vm, tr: &Value, x: Xf, views: &FxMap<usize, Value>, solid: &mut Vec<(f32, f32)>, lists: &mut Vec<ListSpan>) {
        for ch in children(tr) {
            if let Some(cx) = self.now(&ch, &x) {
                self.rows_of(vm, &ch, cx, views, solid, lists);
            }
        }
    }

    /// The rows (from the top of `tr`) the content of a scroll view really takes: the first top and the lowest bottom of what it holds,
    /// the scroll view's own contents seen at their scroll position zero.
    fn content_rows(&self, vm: &Vm, tr: &Value, x: Xf, views: &FxMap<usize, Value>) -> Option<(f32, f32)> {
        let mut solid = vec![];
        let mut lists = vec![];
        let none = FxMap::default();
        let _ = views;
        let top = vertical_bounds(x).0;
        // the viewport's content: the scroll rect's content transform (slid up by its offset) else the children
        let content = views.get(&id(tr)?).and_then(|comp| with_comp(comp, |c| match &c.k {
            CK::ScrollRect { content, .. } => Some(content.clone()),
            _ => None,
        }).flatten());
        let (node, at, shift) = match content {
            Some(c) if !c.is_null() => {
                let cx = xf(vm, &c);
                let (ct, _) = vertical_bounds(cx);
                (c, cx, top - ct)
            }
            _ => (tr.clone(), self.holder.get(&id(tr)?).copied().unwrap_or(x), 0.0),
        };
        self.unclipped.set(true);
        let boxes = self.frame_edges.borrow().len();
        self.rows_of(vm, &node, at, &none, &mut solid, &mut lists);
        self.unclipped.set(false);
        let bottom = solid.iter().map(|s| s.1).chain(lists.iter().map(|l| l.bottom)).fold(f32::MIN, f32::max);
        // a framed box also needs its bottom line (8 rows) and a margin
        let margin = if framed(&go_of(tr)) { 12.0 } else { 2.0 };
        // the box around the last row is shown down to its own bottom line
        let edge = self.frame_edges.borrow()[boxes..].iter().copied().map(|e| e + FRAME_LINE / 2.0).filter(|e| *e <= bottom + 3.0 * FRAME_LINE).fold(f32::MIN, f32::max);
        let bottom = if framed(&go_of(tr)) { bottom.max(edge - 2.0) } else { bottom };
        // (a tall one is a backdrop, not a row)
        let first = solid.iter().filter(|s| s.1 - s.0 < 60.0).map(|s| s.0 + PAD).chain(lists.iter().map(|l| l.top)).fold(f32::MAX, f32::min);
        (bottom > f32::MIN).then(|| (first + shift - top, (bottom + shift - top + margin).max(0.0)))
    }

    /// The bolts on the frame's top and bottom edges at the player column's side follow the frame edge (L held: the column
    /// is not fitted, but its bolts must stay where they are without L).
    fn fix_corner_bolts(&mut self, roots: &[(String, Value, Xf)], v: f32) {
        for (_, bolt, x) in roots.iter().filter(|(n, _, x)| n.starts_with("Middle Bolt") && left(*x) < 200.0) {
            let y = 600.0 - x.origin[1];
            if y > 570.0 {
                let mut fixed = *x;
                fixed.origin[1] += 600.0 - v;
                self.rects.insert(id(bolt).unwrap(), fixed);
            }
        }
    }

    /// The menu list while L is held (see `console_vertical`): the player column's frame (same rectangle, same sliced
    /// sprite, so the same borders and bolts), the menu buttons inside it at the full inner width less `SLOT_GAP` on each
    /// side, scrolling inside the frame when the rows are too few. The buttons are clipped at the frame's inner edge and
    /// pass under its corner bolts (the renderer draws the corners again over the list).
    fn lay_out_list(&mut self, vm: &Vm, panel: &Value, f: Xf, (x0, column_width): (f32, f32), v: f32) {
        // the frame line of the game's panel sprite (TestBorder) is 8 pixels thick
        const FRAME: f32 = 8.0;
        const SLOT_GAP: f32 = 3.0;
        let Some(view) = children(panel).into_iter().find(|n| with_go(&go_of(n), |g| g.name == "Panel").unwrap_or(false)) else { return };
        let Some(content) = children(&view).into_iter().find(|n| with_go(&go_of(n), |g| g.name == "Content").unwrap_or(false)) else { return };
        let mut slots: Vec<(Value, Xf)> = children(&content).into_iter()
            .filter(|n| with_go(&go_of(n), |g| g.name != "Button Shower").unwrap_or(false))
            .map(|n| { let x = xf(vm, &n); (n, x) }).collect();
        slots.sort_by(|a, b| vertical_bounds(a.1).0.total_cmp(&vertical_bounds(b.1).0));
        let Some(&(_, first)) = slots.first() else { return };
        let v = v.min(600.0);
        let pitch = slots.get(1).map_or(27.0, |(_, x)| vertical_bounds(*x).0 - vertical_bounds(first).0);
        let w = column_width.max(width(f));
        let shift = |x: Xf, dx: f32, dy: f32| {
            let (t, b) = vertical_bounds(x);
            vertical(horizontal(x, left(x) + dx, width(x)), t + dy, b - t)
        };
        self.rects.insert(id(panel).unwrap(), vertical(horizontal(f, x0, w), 0.0, v));
        let inner = vertical(horizontal(xf(vm, &view), x0, w), 0.0, v);
        self.rects.insert(id(&view).unwrap(), inner);
        self.rects.insert(id(&content).unwrap(), inner);
        // the panel's other parts (its title, the scrollbar, the shop button moved to Info 'n Stuff) are put away
        for n in children(panel).into_iter().chain(children(&view)) {
            if !crate::unity::same(&n, &view) && !crate::unity::same(&n, &content) {
                let x = xf(vm, &n);
                self.map_rects(&n, x, &|r| shift(r, -2000.0, 0.0));
            }
        }
        let (top, bottom) = (FRAME, v - FRAME);
        let extra = (2.0 * SLOT_GAP + slots.len() as f32 * pitch - (bottom - top)).max(0.0);
        let pan = self.pan(LIST, extra);
        let slot_x = x0 + FRAME + SLOT_GAP;
        let grow = (w - 2.0 * (FRAME + SLOT_GAP)) / width(first).max(1.0);
        for (i, (n, x)) in slots.iter().enumerate() {
            let dy = top + SLOT_GAP + i as f32 * pitch - pan - vertical_bounds(*x).0;
            let from = left(*x);
            self.map_rects(n, *x, &|r| {
                let (t, b) = vertical_bounds(r);
                vertical(horizontal(r, slot_x + (left(r) - from) * grow, width(r) * grow), t + dy, b - t)
            });
        }
        let clip = [x0 + FRAME, top, x0 + w - FRAME, bottom];
        self.clips.insert(id(&content).unwrap(), ScrollClip { bounds: clip, rows: None });
        // owner: none (the game's own scrollbar art is not drawn), the region only serves the stick, the wheel and the cursor
        self.region(LIST, usize::MAX, clip, extra, Value::Null, 0.0, 0.0, [-100.0, 0.0, -90.0, 10.0], slots.len() as f32 * pitch);
    }

    /// `remap` that keeps scroll views whole: a view gets its new edges, its contents only slide (by its inner pan).
    fn remap_fit(&mut self, tr: &Value, now: Xf, f: &dyn Fn(f32) -> f32, inner: &FxMap<usize, (f32, Option<&str>)>, edges: f32) {
        let key = id(tr).unwrap_or(0);
        let h = now.h * now.scale[1].abs();
        let top = 600.0 - (now.origin[1] + (1.0 - now.pivot[1]) * h);
        if self.rigid.contains(&key) {
            let dy = f(top) - top;
            return self.map_rects(tr, now, &|r| { let (t, b) = vertical_bounds(r); vertical(r, t + dy, b - t) });
        }
        if let Some(&(pan, rows)) = inner.get(&key) {
            let (a, b) = (f(top), f(top + h));
            self.rects.insert(key, vertical(now, a, (b - a).max(0.0)));
            let shift = a - top - pan;
            for child in children(tr) {
                if let Some(cx) = self.now(&child, &now) {
                    let go = go_of(&child);
                    let offset = if frame_corner(&go) {
                        if 600.0 - cx.origin[1] < top + h / 2.0 { a - top } else { b - top - h }
                    } else if scrolls_with_block(&go, rows) { shift } else { a - top };
                    self.remap(&child, cx, &move |y| y + offset, 0.0);
                }
            }
            return;
        }
        let next = if h >= edges {
            let (a, b) = (f(top), f(top + h));
            vertical(now, a, (b - a).max(0.0))
        } else {
            let c = f(top + h / 2.0);
            vertical(now, c - h / 2.0, h)
        };
        if next.h + 0.5 < now.h && now.h >= 18.0 && with_go(&go_of(tr), |g| {
            g.comps.iter().any(|c| with_comp(c, |c| {
                c.enabled && matches!(&c.k, CK::Text(text) if !text.best_fit && text.vov == 0 && !text.text.trim().is_empty())
            }).unwrap_or(false))
        }).unwrap_or(false) {
            // Keep complete multiline labels readable when their section gets shorter.
            self.text_fit.insert(key);
        }
        self.rects.insert(key, next);
        for child in children(tr) {
            if let Some(cx) = self.now(&child, &now) {
                self.remap_fit(&child, cx, f, inner, edges);
            }
        }
    }

    /// Moves a subtree vertically through `f` (rows, y down). Nodes at least `edges` tall map both edges (panels stretch
    /// or shrink); smaller ones map their centre and keep their size (buttons and texts are not squashed).
    fn remap(&mut self, tr: &Value, now: Xf, f: &dyn Fn(f32) -> f32, edges: f32) {
        self.map_rects(tr, now, &|rect| {
            let (top, bottom) = vertical_bounds(rect);
            if bottom - top >= edges {
                let (a, b) = (f(top), f(bottom));
                vertical(rect, a, (b - a).max(0.0))
            } else {
                let h = bottom - top;
                let center = f(top + h / 2.0);
                vertical(rect, center - h / 2.0, h)
            }
        });
    }

    fn map_rects(&mut self, tr: &Value, now: Xf, map: &impl Fn(Xf) -> Xf) {
        if let Some(key) = id(tr) {
            self.rects.insert(key, map(now));
        }
        for child in children(tr) {
            if let Some(cx) = self.now(&child, &now) {
                self.map_rects(&child, cx, map);
            }
        }
    }

    fn slide(&mut self, tr: &Value, now: Xf, by: [f32; 2]) {
        self.map_rects(tr, now, &|mut r| { r.origin = [r.origin[0] + by[0], r.origin[1] + by[1]]; r });
    }

    fn place(&mut self, tr: &Value, source: Xf, target: Xf, area: Area) {
        let Some((area, training_viewport)) = with_go(&go_of(tr), |g| (g.active && !g.port_hidden).then(|| (match g.name.as_str() {
            "Attack Panel" | "Defense Panel" | "Augments Menu" | "Blood Magic Menu" |
            "Advanced Training Menu" | "NGU Menu + All NGU" | "NGU Menu" if width(target) > width(source) => {
                Area::Table(Columns {
                    left: left(source),
                    width: width(source),
                    growth: width(target) - width(source),
                    moved: left(target) - left(source),
                })
            }
            "Adventure Menu" => Area::Adventure,
            "Boss Menu" => Area::Boss,
            "Wandoos 98 Menu" => Area::Wandoos,
            "Wishes Menu" => Area::Wishes,
            _ if matches!(area, Area::Flow) && width(target) > width(source) && g.comps.iter().any(|c| {
                with_comp(c, |c| c.enabled && matches!(&c.k, CK::Layout { kind, .. } if kind == "GridLayoutGroup"))
                    .unwrap_or(false)
            }) => Area::Grid,
            _ => area,
        }, g.name == "Train Attack Menu + Scripts"))).flatten() else {
            return;
        };
        if let Some(key) = id(tr) {
            self.rects.insert(key, target);
        }
        for child in children(tr) {
            let Some((x, next, child_area)) = with_go(&go_of(&child), |g| {
                if !g.active || g.port_hidden {
                    return None;
                }
                let x = child_rect(&source, &child)?;
                let (mut next, child_area) = position(&child, g.name.as_str(), &g.comps, area, source, target, x, self.width() - BASE + self.shift);
                next.origin[1] += target.origin[1] - source.origin[1];
                if training_viewport && g.name == "Contents" {
                    // Basic Training's full-height scroll content has no scroll range.
                    // Keep it inside its mask even if the original scene supplied an offset.
                    let view_h = target.h * target.scale[1].abs();
                    let content_h = next.h * next.scale[1].abs();
                    if view_h > 0.0 && (content_h - view_h).abs() < 0.5 {
                        next.origin[1] = target.origin[1] + next.pivot[1] * content_h - target.pivot[1] * view_h;
                    }
                }
                Some((x, next, child_area))
            }).flatten() else { continue };
            self.place(&child, x, next, child_area);
        }
    }
}

pub fn pc_resolution(w: i32, h: i32) -> (i32, i32) {
    match (w, h) {
        (960, 600) | (1280, 800) | (1440, 900) | (1680, 1050) => (w, w * 9 / 16),
        _ => (w, h),
    }
}

pub(crate) fn pc_resolution_label(label: &str) -> Option<String> {
    let (w, h) = label.split_once(" * ")?;
    let (w, h) = (w.parse().ok()?, h.parse().ok()?);
    let (_, height) = pc_resolution(w, h);
    (height != h).then(|| format!("{w} * {height}"))
}

pub(crate) fn rebuild(vm: &mut Vm) {
    if vm.eng.desktop_layout.width() <= BASE && !vm.eng.desktop_layout.console {
        return;
    }
    let mut desktop = std::mem::take(&mut vm.eng.desktop_layout);
    let held = desktop.holds(vm);
    if held && check() {
        let before = desktop.picture();
        desktop.rebuild(vm);
        let after = desktop.picture();
        assert!(before == after, "a skipped layout differs:\n{}", before.iter().filter(|l| !after.contains(l)).chain(after.iter().filter(|l| !before.contains(l))).take(20).cloned().collect::<Vec<_>>().join("\n"));
    } else if !held {
        desktop.rebuild(vm);
    }
    if !held {
        if crate::unity::layout_log() {
            crate::elog!("[layout] rebuilt");
        }
        desktop.stamp = Some(desktop.stamp(vm));
    }
    vm.eng.desktop_layout = desktop;
}

/// `NGU_LAYOUT_CHECK=1`: computes every skipped layout anyway and stops if it differs (tests and long runs).
fn check() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("NGU_LAYOUT_CHECK").is_some())
}

/// Moves the anchors of a slider's fill or handle. Bars move all the time and hold nothing apart: their rectangle follows
/// alone, without a new layout, when the layout left them where the scene puts them.
pub(crate) fn set_anchors(desktop: &mut DesktopLayout, tr: &Value, axis: usize, (min, max): (f32, f32)) {
    let parent = with_tr(tr, |t| t.parent.clone()).unwrap_or_default();
    let at = |desktop: &DesktopLayout| child_rect(&desktop.rect(&parent)?, tr);
    let (kept, before) = (desktop.rect(tr), at(desktop));
    let unchanged = with_tr(tr, |t| {
        let same = (t.amin[axis], t.amax[axis]) == (min, max);
        t.amin[axis] = min;
        t.amax[axis] = max;
        same
    }).unwrap_or(true);
    let shown = crate::unity::mark_visual(tr);
    if unchanged || !shown {
        return;
    }
    let Some(kept) = kept else { return };
    match (before, at(desktop), id(tr)) {
        (Some(before), Some(after), Some(key)) if close(kept, before) && children(tr).is_empty() => {
            desktop.rects.insert(key, after);
        }
        _ => crate::unity::bump_scene(tr),
    }
}

/// Moves a panel that shakes in place: its rectangles follow alone, without a new layout.
pub(crate) fn shake(vm: &mut Vm, tr: &Value, to: [f32; 3]) {
    let before = xf(vm, tr).origin;
    crate::ui::set_world_pos(vm, tr, to);
    let by = [to[0] - before[0], to[1] - before[1]];
    match vm.eng.desktop_layout.rect(tr) {
        Some(now) if by.iter().all(|d| d.abs() <= crate::motion::SHAKE) => {
            vm.eng.desktop_layout.slide(tr, now, by);
            crate::unity::mark_visual(tr);
        }
        _ => crate::unity::mark_dirty(tr),
    }
}

fn close(a: Xf, b: Xf) -> bool {
    [(a.origin[0], b.origin[0]), (a.origin[1], b.origin[1]), (a.w, b.w), (a.h, b.h), (a.scale[0], b.scale[0]), (a.scale[1], b.scale[1])]
        .iter().all(|(a, b)| (a - b).abs() < 0.02)
}

fn written(comp: &Value) -> String {
    with_comp(comp, |c| if let CK::Text(t) = &c.k { t.text.clone() } else { String::new() }).unwrap_or_default()
}

/// The text a node shows (its Text component's), empty when it has none.
fn text_of(tr: &Value) -> String {
    with_go(&go_of(tr), |g| g.comps.iter().find_map(|c| with_comp(c, |c| match &c.k {
        CK::Text(t) if c.enabled => Some(t.text.clone()),
        _ => None,
    }).flatten())).flatten().unwrap_or_default()
}

pub(crate) fn id(tr: &Value) -> Option<usize> {
    match tr {
        Value::Obj(o) => Some(Rc::as_ptr(o) as usize),
        _ => None,
    }
}

pub(crate) fn children(tr: &Value) -> Vec<Value> {
    with_tr(tr, |t| t.children.clone()).unwrap_or_default()
}

fn child_rect(parent: &Xf, tr: &Value) -> Option<Xf> {
    with_tr(tr, |t| child_xf(parent, t))
}

fn width(x: Xf) -> f32 {
    x.w * x.scale[0].abs()
}

/// The height of one line of a text (the game's Arial).
fn line_height(tr: &Value) -> f32 {
    with_go(&go_of(tr), |g| g.comps.iter().find_map(|c| with_comp(c, |c| if let CK::Text(t) = &c.k { Some(t.size as f32 * 1.15) } else { None }).flatten())).flatten().unwrap_or(0.0)
}

fn left(x: Xf) -> f32 {
    x.origin[0] - x.pivot[0] * width(x)
}

fn center(x: Xf) -> f32 {
    left(x) + width(x) / 2.0
}

fn horizontal(mut x: Xf, left: f32, w: f32) -> Xf {
    if x.scale[0] != 0.0 {
        x.w = w / x.scale[0].abs();
        x.origin[0] = left + x.pivot[0] * w;
    }
    x
}

/// Piecewise-linear map of rows: (from, to) pairs; past the last pair rows shift.
fn piecewise(y: f32, map: &[(f32, f32)]) -> f32 {
    for w in map.windows(2) {
        let ((a0, b0), (a1, b1)) = (w[0], w[1]);
        if y <= a1 {
            return b0 + (y - a0) * (b1 - b0) / (a1 - a0).max(1e-3);
        }
    }
    let (a, b) = map[map.len() - 1];
    y - a + b
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowKind {
    Content,
    List,
    Gap,
}

fn row_runs(bounds: [f32; 2], solid: &[(f32, f32)], lists: &[ListSpan]) -> Vec<(RowKind, f32, f32)> {
    let [start, end] = bounds;
    let mut cuts = vec![start, end];
    for (a, b) in solid.iter().copied().chain(lists.iter().map(|l| (l.top, l.bottom))) {
        cuts.extend([a.clamp(start, end), b.clamp(start, end)]);
    }
    cuts.sort_by(f32::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    let mut runs: Vec<(RowKind, f32, f32)> = Vec::new();
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let middle = (a + b) / 2.0;
        let kind = if solid.iter().any(|&(s, e)| s <= middle && middle < e) {
            RowKind::Content
        } else if lists.iter().any(|l| l.top <= middle && middle < l.bottom) {
            RowKind::List
        } else {
            RowKind::Gap
        };
        match runs.last_mut() {
            Some(run) if run.0 == kind => run.2 = b,
            _ => runs.push((kind, a, b)),
        }
    }
    runs
}

/// The least a scroll view's run may be pressed to without hiding anything: what its content really takes.
fn list_floors(runs: &[(RowKind, f32, f32)], lists: &[ListSpan]) -> Vec<f32> {
    runs.iter().map(|&(kind, a, b)| {
        if kind != RowKind::List { return 0.0; }
        // a list may start above its run (solid rows lie over its first rows): those rows are not the run's to give
        let real = lists.iter().filter(|l| l.top < b - 0.5 && l.bottom > a + 0.5).map(|l| l.real - (a - l.top).max(0.0)).fold(0.0, f32::max);
        real.max(LIST_MIN_REAL).min(b - a)
    }).collect()
}

/// A gap made smaller around one frame line: the line keeps its thickness and what is left is shared between its two sides,
/// so that a title is never against the line while there is room on the other side.
fn line_margins(map: Vec<(f32, f32)>, runs: &[(RowKind, f32, f32)], edges: &[f32]) -> Vec<(f32, f32)> {
    let half = FRAME_LINE / 2.0;
    let mut out = vec![map[0]];
    for (run, ends) in runs.iter().zip(map.windows(2)) {
        let ((a, to), (b, end)) = (ends[0], ends[1]);
        let inside: Vec<f32> = edges.iter().copied().filter(|e| *e - half >= a && *e + half <= b).collect();
        let (first, last) = inside.iter().fold((f32::MAX, f32::MIN), |(l, h), e| (l.min(*e), h.max(*e)));
        let (thick, room) = (last - first + FRAME_LINE, end - to - (last - first + FRAME_LINE));
        if run.0 == RowKind::Gap && a > 0.0 && b < 600.0 && !inside.is_empty() && last - first < 12.0 && room > 0.0 && end - to < b - a - 0.5 {
            let (above, below) = (first - half - a, b - last - half);
            let at = to + above.min((room / 2.0).max(room - below));
            out.extend([(first - half, at), (last + half, at + thick)]);
        }
        out.push((b, end));
    }
    out
}

/// How many frame lines (the top or bottom of a box) lie in each gap run: lines closer than a frame's thickness are one.
fn border_gaps(runs: &[(RowKind, f32, f32)], edges: &[f32]) -> Vec<u8> {
    runs.iter().map(|&(kind, a, b)| {
        if kind != RowKind::Gap { return 0; }
        let mut inside: Vec<f32> = edges.iter().copied().filter(|e| *e >= a - 4.0 && *e <= b + 4.0).collect();
        inside.sort_by(f32::total_cmp);
        inside.dedup_by(|x, y| (*x - *y).abs() < 12.0);
        inside.len() as u8
    }).collect()
}

/// `scroll`: only the last stage (scroll views pressed down to a few lines, their content scrolling inside) instead of the
/// first three.
fn trim_rows(runs: &[(RowKind, f32, f32)], sizes: &mut [f32], floors: &[f32], borders: &[u8], scroll: bool, need: &mut f32, [start, end]: [f32; 2], edge_gap: f32) {
    // gaps first, then the scroll views down to what they really hold, then the gaps again down to a few rows, then
    // (scrolling inside) the scroll views down to a few lines
    let stages = [(RowKind::Gap, GAP, false), (RowKind::List, 0.0, true), (RowKind::Gap, TIGHT_GAP, false), (RowKind::List, LIST_FLOOR, false)];
    for &(kind, minimum, real) in if scroll { &stages[3..] } else { &stages[..3] } {
        if *need <= 0.01 {
            break;
        }
        let available = |i: usize, &(k, a, b): &(RowKind, f32, f32), size: f32| {
            if k != kind { return 0.0; }
            let edge = k == RowKind::Gap && (a - start <= 0.5 || end - b <= 0.5);
            // a gap holding a frame line keeps the line's thickness and a margin on each side (less where the game's own is small)
            let line = if k == RowKind::Gap && borders[i] > 0 { f32::from(borders[i]) * if minimum >= GAP { 20.0 } else { (0.8 * (b - a)).clamp(10.0, 14.0) } } else { 0.0 };
            let least = if real { floors[i] } else if k == RowKind::List { LIST_FLOOR.min(floors[i]) } else if edge { edge_gap } else { minimum.max(line) };
            (size - least).max(0.0)
        };
        let room: f32 = runs.iter().zip(sizes.iter()).enumerate().map(|(i, (r, &s))| available(i, r, s)).sum();
        if room > 0.0 {
            let take = (*need).min(room);
            let cuts: Vec<f32> = runs.iter().zip(sizes.iter()).enumerate().map(|(i, (r, &s))| available(i, r, s) * take / room).collect();
            for (size, cut) in sizes.iter_mut().zip(cuts) {
                *size -= cut;
            }
            *need -= take;
        }
    }
}

/// Takes `need` rows from everything but the lists and the margins at the frame edges, in proportion.
fn press_rows(runs: &[(RowKind, f32, f32)], sizes: &mut [f32], need: &mut f32) {
    let last = runs.len().saturating_sub(1);
    let gives = |i: usize| runs[i].0 != RowKind::List && !(runs[i].0 == RowKind::Gap && (i == 0 || i == last));
    let total: f32 = (0..runs.len()).filter(|&i| gives(i)).map(|i| sizes[i]).sum();
    if total <= *need { return; }
    let k = (total - *need) / total;
    (0..runs.len()).filter(|&i| gives(i)).for_each(|i| sizes[i] *= k);
    *need = 0.0;
}

fn row_map(runs: &[(RowKind, f32, f32)], sizes: &[f32], start: f32, mut at: f32) -> Vec<(f32, f32)> {
    let mut map = vec![(start, at)];
    for (run, size) in runs.iter().zip(sizes) {
        at += size;
        map.push((run.2, at));
    }
    map
}

/// Where a text's first line starts in a rectangle `h` rows tall. `block` counts the blank lines it ends with: they are
/// drawn, and lift a centred text.
fn text_offset(h: f32, block: f32, align: i32) -> f32 {
    (h - block).max(0.0) * (align / 3) as f32 / 2.0
}

fn vertical_bounds(x: Xf) -> (f32, f32) {
    let height = x.h * x.scale[1].abs();
    let top = 600.0 - (x.origin[1] + (1.0 - x.pivot[1]) * height);
    (top, top + height)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At the 100 % text size the bag's last column starts past the game's own 960 units: it is still on the page.
    #[test]
    fn a_wider_page_keeps_its_last_column() {
        let cell = Xf { origin: [976.0, 330.0], scale: [1.0; 2], rot: 0.0, w: 50.0, h: 50.0, pivot: [0.0, 1.0] };
        assert!(!visible(cell));
        assert!(visible_within(cell, 960.0 * 600.0 / 544.0));
    }

    #[test]
    fn scrollbar_thumb_reaches_both_ends_of_its_own_track() {
        let block = ScrollRegion {
            key: 10, owner: 10, view: [0.0, 10.0, 100.0, 110.0],
            extra: 40.0, native: Value::Null, native_range: 60.0,
            native_off: 60.0, track: [100.0, 10.0, 110.0, 110.0], content: 200.0, from_end: false,
        };
        assert_eq!(block.grip(0.0), (40.0, 50.0));
        assert_eq!(block.grip(40.0), (60.0, 50.0));
    }

    #[test]
    fn a_squeezed_frame_line_keeps_a_margin_on_both_sides() {
        let runs = [(RowKind::Content, 0.0, 64.0), (RowKind::Gap, 64.0, 104.0), (RowKind::Content, 104.0, 120.0)];
        // the line (92 to 100) had 28 rows above and 4 below; 20 rows are left: 8 above, 4 below
        let map = line_margins(vec![(0.0, 0.0), (64.0, 64.0), (104.0, 84.0), (120.0, 100.0)], &runs, &[96.0]);
        assert_eq!(&map[2..4], &[(92.0, 72.0), (100.0, 80.0)]);
    }

    #[test]
    fn pressing_rows_spares_the_edges_and_the_lists() {
        let runs = [(RowKind::Gap, 0.0, 10.0), (RowKind::Content, 10.0, 60.0), (RowKind::List, 60.0, 160.0), (RowKind::Content, 160.0, 210.0), (RowKind::Gap, 210.0, 220.0)];
        let (mut sizes, mut need) = ([10.0, 50.0, 100.0, 50.0, 10.0], 10.0);
        press_rows(&runs, &mut sizes, &mut need);
        assert_eq!((sizes, need), ([10.0, 45.0, 100.0, 45.0, 10.0], 0.0));
    }

    #[test]
    fn a_centred_text_is_lifted_by_the_blank_lines_it_ends_with() {
        // Learn, Blood Magic: 660 rows, as many as its rectangle; 595 without its last blank lines
        assert_eq!(text_offset(660.0, 660.0, 4), 0.0);
        assert_eq!(text_offset(660.0, 595.0, 4), 32.5);
        assert_eq!((text_offset(100.0, 40.0, 1), text_offset(100.0, 40.0, 7), text_offset(40.0, 100.0, 4)), (0.0, 60.0, 0.0));
    }

    #[test]
    fn tighten_inner_gaps_before_shortening_lists() {
        let bounds = [0.0, 240.0];
        let solid = [(18.0, 30.0), (44.0, 60.0), (210.0, 222.0)];
        let lists = [ListSpan { tr: Value::Null, top: 60.0, bottom: 210.0, real: 150.0, full: 150.0, head: 0.0 }];
        let runs = row_runs(bounds, &solid, &lists);
        let mut sizes: Vec<_> = runs.iter().map(|(_, start, end)| end - start).collect();
        let mut overflow = 20.0;
        let floors = list_floors(&runs, &lists);
        trim_rows(&runs, &mut sizes, &floors, &vec![0; runs.len()], false, &mut overflow, bounds, EDGE_GAP);

        assert_eq!(overflow, 0.0);
        assert_eq!(sizes, [14.0, 12.0, 2.0, 16.0, 150.0, 12.0, 14.0]);
        let map = row_map(&runs, &sizes, 0.0, 0.0);
        assert_eq!(piecewise(240.0, &map), 220.0);
    }
}

/// `x` with its top edge at `top` (rows, y down) and height `h`.
fn vertical(mut x: Xf, top: f32, h: f32) -> Xf {
    let s = x.scale[1].abs();
    if s != 0.0 {
        x.h = h / s;
        x.origin[1] = 600.0 - top - (1.0 - x.pivot[1]) * h;
    }
    x
}

fn visible(x: Xf) -> bool {
    visible_within(x, BASE)
}

fn visible_within(x: Xf, right: f32) -> bool {
    let h = x.h * x.scale[1].abs();
    let y = x.origin[1] - x.pivot[1] * h;
    width(x) > 1.0 && h > 1.0 && left(x) < right && left(x) + width(x) > 0.0 && y < 600.0 && y + h > 0.0
}

fn content_panel(x: Xf) -> bool {
    let right = left(x) + width(x);
    visible(x) && left(x) >= CONTENT_LEFT - 10.0 && width(x) >= 640.0 && (927.0..=995.0).contains(&right)
}

fn position(tr: &Value, name: &str, comps: &[Value], area: Area, source: Xf, target: Xf, x: Xf, extra: f32) -> (Xf, Area) {
    let delta = left(target) - left(source);
    let grow = width(target) - width(source);
    let keep = |at: f32| horizontal(x, left(x) + delta + at, width(x));
    let stretch = |at: f32, amount: f32| horizontal(x, left(x) + delta + at, width(x) + amount);
    if name.to_ascii_lowercase().starts_with("ghost") {
        return (x, Area::Fixed);
    }
    match area {
        Area::Title => {
            let target = match name {
                "Title (1)" => stretch(0.0, grow),
                "Kartridge Button" | "Kong Button" | "By me" => keep(grow),
                "Desktop Home Options" => return (keep(grow / 2.0), Area::Fixed),
                "Load File Button" | "Start New Game" | "Brian" | "Chicken" => keep(grow / 2.0),
                "Autosave Pod Border" => stretch(0.0, grow * 0.30),
                "Cloud Save Border" => stretch(grow * 0.70, grow * 0.30),
                "LeftPic" => keep(grow * 0.15),
                "RightPic" => keep(grow * 0.85),
                _ => keep(0.0),
            };
            (target, Area::Flow)
        }
        Area::Inventory => match name {
            "Inventory Menu" => (stretch(0.0, grow), Area::Inventory),
            "Current Equipment" => (stretch(0.0, grow), Area::Equipment),
            "Inventory" if width(x) > 600.0 => (stretch(0.0, grow), Area::Bag),
            _ => (flow(name, comps, source, target, x), Area::Flow),
        },
        Area::Equipment => match name {
            "Equipment Display" | "Scrollrect" => (stretch(grow * 0.65, grow * 0.35), Area::Flow),
            "Stats Breakdown" => (keep(grow * 0.55), Area::Fixed),
            name if name.contains("Button") => (keep(grow * 0.55), Area::Fixed),
            _ => (keep(grow * 0.14), Area::Fixed),
        },
        Area::Bag => match name {
            "Equipment Text (3)" => (keep(grow / 2.0), Area::Fixed),
            "Equipment Text (1)" => (keep(grow), Area::Fixed),
            "Inventory" => (keep(0.0), Area::Slots),
            _ => (keep(0.0), Area::Fixed),
        },
        Area::Adventure if name == "Moves Panel" => (stretch(0.0, grow), Area::Moves),
        Area::Moves => {
            // The three authored rows mix stretched anchors and fixed rectangles.
            let column = ((center(x) - center(source)) / 105.0 + 2.5).round().clamp(0.0, 5.0);
            let offset = center(source) + (column - 2.5) * 105.0 - center(x);
            (keep(offset + grow * column / 5.0), Area::Fixed)
        }
        Area::Boss => match name {
            "Player Portrait Frame" | "Player Name" | "Back Button" | "Forward Button" =>
                (keep(grow * 0.12), Area::Fixed),
            "Player HP" => (keep(grow * 0.12 - (center(x) - center(source) + 192.0)), Area::Fixed),
            "Boss Portrait Frame" | "Boss Name" | "Boss Info" | "BadgeButton" =>
                (keep(grow * 0.88), Area::Fixed),
            "Boss HP Bar + Script" => (keep(grow * 0.88 - (center(x) - center(source) - 192.0)), Area::Fixed),
            _ => (flow(name, comps, source, target, x), Area::Flow),
        },
        Area::Wandoos if name == "Controller" => (stretch(0.0, grow), Area::EdgeBolts),
        Area::EdgeBolts if name.starts_with("Middle Bolt") => {
            let shift = if center(x) > center(source) { grow } else { 0.0 };
            (keep(shift), Area::Fixed)
        }
        Area::Wishes if name == "Slots" => (stretch(0.0, grow), Area::Grid),
        Area::Grid => {
            let span = width(source) - width(x);
            let fraction = if span > 0.0 { ((left(x) - left(source)) / span).clamp(0.0, 1.0) } else { 0.0 };
            (keep(grow * fraction), Area::Fixed)
        }
        Area::Slots if name.starts_with("Slot (") => {
            let column = ((left(x) - 326.0) / 50.0).round().rem_euclid(12.0);
            (keep(extra * column / 11.0), Area::Fixed)
        }
        Area::Fixed | Area::Slots => (keep(0.0), Area::Fixed),
        Area::Scale => {
            let r = width(target) / width(source).max(1e-3);
            (horizontal(x, left(target) + (left(x) - left(source)) * r, width(x) * r), Area::Scale)
        }
        Area::Table(columns) => {
            if width(x) >= columns.width * 0.65 || name.starts_with("Middle Bolt") {
                return (flow(name, comps, source, target, x), Area::Table(columns));
            }
            // In the scene, some rows report only the size of their first cell.
            // Use the table coordinates for the other cells and the column headings.
            let (min, max) = children(tr).iter().filter_map(|ch| child_rect(&x, ch)).fold(
                (left(x), left(x) + width(x)),
                |(start, end), cell| (start.min(left(cell)), end.max(left(cell) + width(cell))),
            );
            let at = (left(x) + width(x) / 2.0 - columns.left) / columns.width;
            let next = if max - min > columns.width * 0.65 { Area::Table(columns) } else { Area::Fixed };
            (horizontal(x, left(x) + columns.moved + columns.growth * at.clamp(0.0, 1.0), width(x)), next)
        }
        _ => (flow(name, comps, source, target, x), Area::Flow),
    }
}

fn flow(name: &str, comps: &[Value], source: Xf, target: Xf, x: Xf) -> Xf {
    let w = width(source);
    let extra = width(target) - w;
    let offset = left(x) - left(source);
    let child_w = width(x);
    let at = left(target) + offset;
    if extra.abs() < 0.01 {
        return horizontal(x, at, child_w);
    }
    let mut image = false;
    let mut sliced = false;
    let mut text = false;
    let mut control = false;
    for comp in comps {
        with_comp(comp, |c| match &c.k {
            CK::Image(i) | CK::RawImage(i) if c.enabled => {
                image = !i.sprite.is_null();
                sliced |= i.typ == 1 && with_comp(&i.sprite, |s| {
                    matches!(&s.k, CK::Sprite(s) if s.border.iter().any(|b| *b > 0.0))
                }).unwrap_or(false);
            }
            CK::Text(_) => text = true,
            CK::Sel(_) => control = true,
            _ => {}
        });
    }
    let full = w > 1.0 && child_w >= w * 0.90 && offset.abs() < 20.0;
    let fits = w > 1.0 && offset >= -16.0 && offset + child_w <= w + 16.0;
    let h = x.h * x.scale[1].abs();
    let compact_art = image && name.ends_with("Frame") && h >= child_w * 0.72 && h <= child_w * 1.5;
    let expand = fits && x.rot.abs() < 0.001 && !control && !compact_art && child_w >= 72.0 &&
        (sliced || name == "Pit Image" || !image && (full || child_w >= w * 0.65 || text && child_w >= 145.0));
    if expand {
        let fraction = if full { 0.0 } else { (offset / w).clamp(0.0, 1.0) };
        let gain = if full { extra } else { extra * child_w / w };
        return horizontal(x, at + fraction * extra, child_w + gain);
    }
    let fraction = if w > child_w + 1.0 {
        (offset / (w - child_w)).clamp(0.0, 1.0)
    } else {
        0.5
    };
    horizontal(x, at + fraction * extra, child_w)
}
