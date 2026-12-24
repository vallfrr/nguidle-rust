//! Unity UI rendering: production of a quad list (backend independent) + software rasterizer (PC tests).
use crate::ui::{rotation_axes, view_child_xf, view_width, view_xf, Xf};
use crate::unity::*;
use crate::value::*;
use crate::Vm;
use std::collections::HashMap;
use std::rc::Rc;

pub struct Tex {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>, // RGBA
}

pub const TEX_WHITE: u32 = 0;
pub const TEX_ATLAS: u32 = 1;
pub const ATLAS_SIZE: usize = 1024;

fn select_achievement(mut texture: Tex, locked: bool) -> Tex {
    let (w, h) = (texture.w, texture.h);
    let edge = (0..w * h).filter(|i| i % w == 0 || i % w == w - 1 || *i < w || *i >= w * (h - 1));
    let similar = |pixel: &[u8], color: [u8; 3]| {
        pixel[..3].iter().zip(color).all(|(&a, b)| a.abs_diff(b) <= 17)
    };
    let background = [[120, 134, 143], [90, 130, 142]].into_iter().map(|color| {
        let count = edge.clone().filter(|&i| similar(&texture.px[i * 4..], color)).count();
        (count, color)
    }).max_by_key(|(count, _)| *count).filter(|(count, _)| *count >= (w + h) / 2);
    let selected = crate::save_slots::SELECTION_COLOR.map(|v| (v * 255.0 + 0.5) as u8);
    let darken = |pixel: &mut [u8]| {
        if locked { for channel in &mut pixel[..3] { *channel = (f32::from(*channel) * 0.45) as u8; } }
    };
    if let Some((_, color)) = background {
        let mut seen = vec![false; w * h];
        let mut stack: Vec<_> = edge.collect();
        while let Some(i) = stack.pop() {
            if seen[i] || !similar(&texture.px[i * 4..], color) { continue; }
            seen[i] = true;
            if i % w > 0 { stack.push(i - 1); }
            if i % w + 1 < w { stack.push(i + 1); }
            if i >= w { stack.push(i - w); }
            if i + w < w * h { stack.push(i + w); }
        }
        for (pixel, replace) in texture.px.chunks_exact_mut(4).zip(seen) {
            if replace { pixel.copy_from_slice(&selected); } else { darken(pixel); }
        }
    } else if w > 8 && h > 8 {
        // Artwork without a plain background keeps its full image, inset onto the selection fill.
        let source = texture.px.clone();
        for (i, pixel) in texture.px.chunks_exact_mut(4).enumerate() {
            let (x, y) = (i % w, i / w);
            if (4..w - 4).contains(&x) && (4..h - 4).contains(&y) {
                let src = ((y - 4) * h / (h - 8) * w + (x - 4) * w / (w - 8)) * 4;
                pixel.copy_from_slice(&source[src..src + 4]);
                darken(pixel);
            } else {
                pixel.copy_from_slice(&selected);
            }
        }
    }
    texture
}

/// The corner pieces of a framed panel's sliced sprite and nothing else (`<texture>#corners-<border>`): the four
/// `border` x `border` corners keep the frame's own pixels except the panel's fill colour, the rest is transparent. Drawn
/// over a panel's contents, things scrolling inside the frame pass under its bolts (console mode's menu list).
fn corners_only(mut texture: Tex, border: usize) -> Tex {
    let (w, h) = (texture.w, texture.h);
    if w < 2 * border + 1 || h < 2 * border + 1 {
        return texture;
    }
    let centre = (h / 2 * w + w / 2) * 4;
    let fill: [u8; 4] = texture.px[centre..centre + 4].try_into().unwrap();
    for (i, pixel) in texture.px.chunks_exact_mut(4).enumerate() {
        let (x, y) = (i % w, i / w);
        let corner = (x < border || x >= w - border) && (y < border || y >= h - border);
        if !corner || *pixel == fill {
            pixel.copy_from_slice(&[0, 0, 0, 0]);
        }
    }
    texture
}

fn read_texture(key: &str) -> Option<Tex> {
    if let Some((file, border)) = key.split_once("#corners-") {
        return Some(corners_only(read_texture(file)?, border.parse().ok()?));
    }
    let (file, selection) = match key.split_once('#') {
        Some((file, "selected")) if file.starts_with("steam-achievements/") => (file, Some(false)),
        Some((file, "selected-locked")) if file.starts_with("steam-achievements/") => (file, Some(true)),
        _ => (key, None),
    };
    let file = format!("tex/{}.png", file.replace(':', "_"));
    let texture = load_png_bytes(&crate::assets::read(&file)?)?;
    Some(match selection {
        Some(locked) => select_achievement(texture, locked),
        None => texture,
    })
}

thread_local! {
    /// The thread's parsed fonts, shared by the renderer and the layout's text measuring (one copy in memory)
    static FONT_POOL: std::cell::RefCell<HashMap<String, Option<Rc<fontdue::Font>>>> = std::cell::RefCell::new(HashMap::new());
}

fn pooled_font(file: &str) -> Option<Rc<fontdue::Font>> {
    if let Some(f) = FONT_POOL.with(|pool| pool.borrow().get(file).cloned()) {
        return f;
    }
    let f = read_font(file).map(Rc::new);
    FONT_POOL.with(|pool| pool.borrow_mut().insert(file.to_string(), f.clone()));
    f
}

fn read_font(file: &str) -> Option<fontdue::Font> {
    let data = crate::assets::read(&format!("fonts/{file}"))?;
    fontdue::Font::from_bytes(data, fontdue::FontSettings::default()).ok()
}

pub(crate) fn prepare_startup_fonts() -> Option<std::thread::JoinHandle<Vec<(String, fontdue::Font)>>> {
    std::thread::Builder::new().name("ngu-fonts".into()).stack_size(512 * 1024).spawn(|| {
        [2487, 2490, 2491, 2492, 2489].into_iter().filter_map(|asset| {
            let name = format!("sharedassets0.assets_{asset}.ttf");
            let font = read_font(&name)?;
            Some((name, font))
        }).collect()
    }).ok()
}

/// Reads pictures on a worker thread, so that opening a page does not wait for them: the small ones of hidden pages ahead, the
/// large ones (a boss, a scenery) once their page is shown, which draws them as soon as they are there.
struct ReadAhead {
    /// a picture, and whether a page on the screen waits for it
    ask: std::sync::mpsc::Sender<(String, bool)>,
    asked: std::collections::HashSet<String>,
    shown: std::collections::HashSet<String>,
    /// asked by the page being drawn: sent once it is drawn, else its own small pictures would wait behind a large one
    wanted: Vec<String>,
    done: std::sync::mpsc::Receiver<(String, Option<Tex>)>,
    ready: HashMap<String, Option<Tex>>,
}

impl ReadAhead {
    /// Larger pictures are left to the page that shows them: they would fill the memory of a console.
    const PIXELS: f32 = 128.0 * 128.0;
    /// Decoded bytes read ahead in one session.
    const BUDGET: usize = 8 << 20;

    fn start() -> Option<Self> {
        let (ask, asks) = std::sync::mpsc::channel::<(String, bool)>();
        let (send, done) = std::sync::mpsc::channel();
        std::thread::Builder::new().name("ngu-pictures".into()).stack_size(512 * 1024).spawn(move || {
            let mut read = 0;
            let mut queue = std::collections::VecDeque::new();
            while let Some(first) = queue.pop_front().or_else(|| asks.recv().ok()) {
                queue.push_front(first);
                queue.extend(asks.try_iter());
                let next = queue.iter().position(|(_, shown)| *shown).unwrap_or(0);
                let Some((key, shown)) = queue.remove(next) else { continue };
                queue.retain(|(other, _)| *other != key);
                if !shown && read > Self::BUDGET {
                    continue;
                }
                let texture = read_texture(&key);
                if !shown {
                    read += texture.as_ref().map_or(0, |t| t.px.len());
                }
                if send.send((key, texture)).is_err() {
                    return;
                }
            }
        }).ok()?;
        Some(Self { ask, asked: Default::default(), shown: Default::default(), wanted: vec![], done, ready: HashMap::new() })
    }

    fn ask(&mut self, key: String) {
        if !self.asked.contains(&key) {
            let _ = self.ask.send((key.clone(), false));
            self.asked.insert(key);
        }
    }

    fn take(&mut self, key: &str) -> Option<Tex> {
        self.ready.extend(self.done.try_iter());
        self.ready.remove(key).flatten()
    }

    /// Whether a picture of the page shown is still being read.
    fn waits(&mut self, key: &str) -> bool {
        self.ready.extend(self.done.try_iter());
        if self.ready.contains_key(key) {
            return false;
        }
        if self.shown.insert(key.to_string()) {
            self.wanted.push(key.to_string());
        }
        true
    }

    fn read_wanted(&mut self) {
        for key in self.wanted.drain(..) {
            let _ = self.ask.send((key, true));
        }
    }
}

pub use platform_api::Quad;

/// Texture key, rectangle, border and pixels per unit of a sprite.
fn sprite(sprite: &Value) -> Option<(String, [f32; 4], [f32; 4], f32)> {
    let (texture, rect, border, ppu) = with_comp(sprite, |k| match &k.k {
        CK::Sprite(s) => Some((s.tex.clone(), s.rect, s.border, s.ppu)),
        _ => None,
    }).flatten()?;
    let key = with_comp(&texture, |k| match &k.k {
        CK::Texture(t) => t.key.clone(),
        _ => String::new(),
    }).unwrap_or_default();
    Some((key, rect, border, ppu))
}

struct Atlas {
    px: Vec<u8>,
    x: usize,
    y: usize,
    row_h: usize,
    dirty: bool,
    map: HashMap<(usize, char, u32), (f32, f32, f32, f32, fontdue::Metrics)>,
}

/// Preferred dimensions of a Text: (width without wrapping, height for `width`).
pub(crate) fn measure_text(vm: &Vm, comp: &Value, width: Option<f32>, tidy: u8) -> Option<(f32, f32)> {
    let t = with_comp(comp, |k| if let CK::Text(t) = &k.k { Some(TextSnap::from(t)) } else { None }).flatten()?;
    if t.text.is_empty() {
        return Some((0.0, 0.0));
    }
    let mut t = t;
    tidy_text(&mut t.text, tidy);
    let runs = parse_rich(&t.text, t.rich, t.color, t.size as f32, t.style & 1 != 0);
    let fr = pick_pooled(vm, &t.font, false)?;
    let fb = pick_pooled(vm, &t.font, true)?;
    let wrap = t.hov == 0 && width.is_some() && tidy != 5;
    let rw = width.unwrap_or(f32::MAX);
    let (mut max_w, mut cur_w, mut lines) = (0f32, 0f32, 1usize);
    let mut last_space_w: Option<f32> = None;
    for r in &runs {
        if r.ch == '\n' {
            max_w = max_w.max(cur_w);
            cur_w = 0.0;
            lines += 1;
            last_space_w = None;
            continue;
        }
        let f = if r.bold { &fb.1 } else { &fr.1 };
        let adv = f.metrics(r.ch, r.size).advance_width.round(); // Unity (FreeType): whole-pixel advances
        if wrap && r.ch != ' ' && cur_w + adv > rw + 0.01 && cur_w > 0.0 {
            match last_space_w {
                Some(ls) => {
                    max_w = max_w.max(ls);
                    cur_w -= ls;
                }
                None => {
                    max_w = max_w.max(cur_w);
                    cur_w = 0.0;
                }
            }
            lines += 1;
            last_space_w = None;
        }
        cur_w += adv;
        if r.ch == ' ' {
            last_space_w = Some(cur_w);
        }
    }
    max_w = max_w.max(cur_w);
    let m = fr.1.horizontal_line_metrics(t.size as f32)?;
    let lh = m.new_line_size.max(t.size as f32) * t.line_spacing;
    Some((max_w, lines as f32 * lh))
}


/// Console layout: a text without its trailing blank lines (`1`), with at most one blank line between paragraphs (`2`),
/// or with none (`3`). The rows the game left empty on purpose (a gap before a bar) are given back to the page.
pub(crate) fn tidy_text(text: &mut String, mode: u8) {
    if mode == 0 {
        return;
    }
    text.truncate(text.trim_end().len());
    if mode == 4 {
        // a shop item's name without its "BOUGHT!" line (the buy button says it)
        if let Some(i) = text.to_lowercase().rfind("bought!") {
            let tail = &text[i + 7..];
            let mut in_tag = false;
            let only_tags = tail.chars().all(|c| { if c == '<' { in_tag = true; true } else if c == '>' { in_tag = false; true } else { in_tag || c.is_whitespace() } });
            if only_tags {
                let cut = text[..i].rfind('\n').unwrap_or(i);
                text.truncate(cut);
                text.truncate(text.trim_end().len());
            }
        }
    }
    if mode == 5 {
        // three short lines become one line
        *text = text.replace('\n', "      ");
    }
    if mode >= 2 && mode < 4 {
        let keep = if mode == 2 { "

" } else { "
" };
        while text.contains("


") || (mode == 3 && text.contains("

")) {
            *text = text.replace(if mode == 3 { "

" } else { "


" }, keep);
        }
    }
}

fn pick_pooled(vm: &Vm, font: &Value, bold: bool) -> Option<(usize, Rc<fontdue::Font>)> {
    let _ = vm;
    let (name, file) = with_comp(font, |c| match &c.k {
        CK::Font { name, file } => (name.clone(), file.clone()),
        _ => (String::new(), String::new()),
    })
    .unwrap_or_default();
    let f = if file.is_empty() || name == "Arial" {
        if bold { "sharedassets0.assets_2490.ttf" } else { "sharedassets0.assets_2492.ttf" }.to_string()
    } else if bold && name == "LiberationSans-Regular" {
        "sharedassets0.assets_2490.ttf".to_string()
    } else {
        file
    };
    let id = f.bytes().fold(0usize, |h, b| h.wrapping_mul(31).wrapping_add(b as usize));
    pooled_font(&f).map(|x| (id, x))
}

pub struct Renderer {
    /// durations (ms) of the last frame: quad building / software rasterization
    pub t_emit: f32,
    pub t_raster: f32,
    pub(crate) layout_us: u32,
    pub w: usize,
    pub h: usize,
    pub fb: Vec<u8>, // RGBA (software backend)
    pub quads: Vec<Quad>,
    pub textures: Vec<Rc<Tex>>, // index = id - 2
    pub tex_keys: Vec<String>,
    /// suffix added to the texture key of the images drawn now (a derived texture, see `read_texture`)
    tex_suffix: Option<String>,
    tex_ids: HashMap<String, Option<u32>>,
    atlas: Atlas,
    scale: f32,
    ox: f32,
    oy: f32,
    vh: f32,
    pub draws: usize,
    gen: u32,
    pub visits: usize,
    pub hits: usize,
    /// active ColorTint tints (target graphic -> Selectable state colour), stack during the traversal
    tints: Vec<(Value, [f32; 4])>,
    tooltip: Option<Value>,
    /// Authored scrollbar components and sprites. Their current styling is read when drawing.
    console_bar: Option<ConsoleBarArt>,
    console_bar_theme: Option<i32>,
    ahead: Option<ReadAhead>,
    /// pictures left out so far because they are still being read: what they belong to is drawn again until they are there
    left_out: u32,
    achievements_asked: bool,
    drawing_overlay: bool,
    /// scroll bars to paint once the whole page is drawn (they sit in the frame line, over the page's frame pieces)
    bars: Vec<Value>,
    subframe_seconds: f64,
    /// screen profile regions (`crate::profile`); empty = the whole game space with the `emit` transform
    pub regions: Vec<crate::profile::Region>,
    /// do not reflow the scene in `emit` (a time-sliced step is in progress: the layout runs between steps only, so the game
    /// state never depends on where a step was cut)
    pub defer_layout: bool,
}

#[derive(Clone, Copy)]
struct Clip {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl Clip {
    fn intersect(self, other: Self) -> Self {
        Self {
            x0: self.x0.max(other.x0),
            y0: self.y0.max(other.y0),
            x1: self.x1.min(other.x1),
            y1: self.y1.min(other.y1),
        }
    }
}

struct Run {
    ch: char,
    color: [f32; 4],
    bold: bool,
    size: f32,
}

impl Renderer {
    /// The quad caches stored in GameObjects reference the atlas and textures of ONE renderer:
    /// each renderer (and each atlas reset) takes a unique global generation, otherwise a new renderer
    /// (window resize, capture) reuses stale quads (blurred text, white squares).
    pub fn new(w: usize, h: usize) -> Renderer {
        Renderer {
            t_emit: 0.0,
            layout_us: 0,
            t_raster: 0.0,
            w,
            h,
            fb: vec![0; w * h * 4],
            quads: vec![],
            textures: vec![],
            tex_keys: vec![],
            tex_suffix: None,
            tex_ids: HashMap::new(),
            atlas: Atlas { px: vec![0; ATLAS_SIZE * ATLAS_SIZE * 4], x: 1, y: 1, row_h: 0, dirty: true, map: HashMap::new() },
            scale: 1.0,
            ox: 0.0,
            oy: 0.0,
            vh: 600.0,
            draws: 0,
            gen: next_gen(),
            visits: 0,
            hits: 0,
            tints: vec![],
            tooltip: None,
            console_bar: None,
            console_bar_theme: None,
            ahead: crate::host_platform::host_tuning().loading_workers.then(ReadAhead::start).flatten(),
            left_out: 0,
            achievements_asked: false,
            drawing_overlay: false,
            bars: vec![],
            subframe_seconds: 0.0,
            regions: vec![],
            defer_layout: false,
        }
    }

    pub fn tex_by_id(&self, id: u32) -> Option<Rc<Tex>> {
        if id < 2 {
            return None;
        }
        self.textures.get(id as usize - 2).cloned()
    }

    /// Pixels of a texture, reloaded from the archive if the CPU copy was freed.
    pub fn tex_load(&mut self, id: u32) -> Option<Rc<Tex>> {
        let i = (id as usize).checked_sub(2)?;
        let t = self.textures.get(i)?.clone();
        if !t.px.is_empty() {
            return Some(t);
        }
        let n = Rc::new(read_texture(&self.tex_keys[i])?);
        self.textures[i] = n.clone();
        Some(n)
    }

    /// Frees the CPU copy (the GPU keeps one) while keeping the dimensions.
    pub fn tex_release(&mut self, id: u32) {
        if let Some(i) = (id as usize).checked_sub(2) {
            if let Some(t) = self.textures.get(i) {
                let (w, h) = (t.w, t.h);
                if !t.px.is_empty() {
                    self.textures[i] = Rc::new(Tex { w, h, px: vec![] });
                }
            }
        }
    }

    pub fn atlas_pixels(&self) -> &[u8] {
        &self.atlas.px
    }
    pub fn atlas_take_dirty(&mut self) -> bool {
        std::mem::replace(&mut self.atlas.dirty, false)
    }

    fn tex(&mut self, dir: &str, key: &str) -> Option<(u32, Rc<Tex>)> {
        if let Some(t) = self.tex_ids.get(key) {
            return t.map(|id| (id, self.textures[id as usize - 2].clone()));
        }
        let _ = dir;
        let ahead = self.ahead.as_mut().and_then(|ahead| {
            ahead.asked.insert(key.to_string());
            ahead.take(key)
        });
        match ahead.or_else(|| read_texture(key)) {
            Some(t) => {
                let id = self.textures.len() as u32 + 2;
                let t = Rc::new(t);
                self.textures.push(t.clone());
                self.tex_keys.push(key.to_string());
                self.tex_ids.insert(key.to_string(), Some(id));
                Some((id, t))
            }
            None => {
                self.tex_ids.insert(key.to_string(), None);
                None
            }
        }
    }

    fn font(&mut self, _dir: &str, file: &str) -> Option<Rc<fontdue::Font>> {
        pooled_font(file)
    }

    pub(crate) fn install_fonts(&mut self, fonts: Vec<(String, fontdue::Font)>) {
        FONT_POOL.with(|pool| pool.borrow_mut().extend(fonts.into_iter().map(|(name, font)| (name, Some(Rc::new(font))))));
    }

    fn pick_font(&mut self, vm: &Vm, font: &Value, bold: bool) -> Option<(usize, Rc<fontdue::Font>)> {
        let dir = vm.eng.assets_dir.clone();
        let (name, file) = with_comp(font, |c| match &c.k {
            CK::Font { name, file } => (name.clone(), file.clone()),
            _ => (String::new(), String::new()),
        })
        .unwrap_or_default();
        let f = if file.is_empty() || name == "Arial" {
            if bold { "sharedassets0.assets_2490.ttf" } else { "sharedassets0.assets_2492.ttf" }.to_string()
        } else if bold && name == "LiberationSans-Regular" {
            "sharedassets0.assets_2490.ttf".to_string()
        } else {
            file
        };
        let id = f.bytes().fold(0usize, |h, b| h.wrapping_mul(31).wrapping_add(b as usize));
        self.font(&dir, &f).map(|x| (id, x))
    }

    // ---------------------------------------------------------------- quad production
    /// Reflow the scene before hit-testing a resized view.
    pub fn prepare_layout(&mut self, vm: &mut Vm) {
        crate::console_mode::key_texts(vm);
        self.run_layout(vm);
        crate::desktop_layout::rebuild(vm);
        crate::save_slots::reflow(vm);
    }

    /// Builds the quad list of the current frame (self.quads).
    pub fn emit(&mut self, vm: &mut Vm, scale: f32, ox: f32, oy: f32) {
        let layout_start = crate::host_platform::host_tuning().time_layout.then(std::time::Instant::now);
        if !self.defer_layout {
            self.prepare_layout(vm);
        }
        if let Some(start) = layout_start {
            self.layout_us = start.elapsed().as_micros() as u32;
        }
        if let Some(ahead) = self.ahead.as_mut().filter(|_| !self.achievements_asked && !vm.at_desktop_start()) {
            // the game only gives this page its pictures (some 90 at once) when it opens
            self.achievements_asked = true;
            for picture in crate::repage::listed(vm, "AllAchievementsController", "achievementSprite") {
                if let Some((key, ..)) = sprite(&picture) {
                    ahead.ask(key);
                }
            }
        }
        self.quads.clear();
        self.scale = scale;
        self.ox = ox;
        self.oy = oy;
        self.vh = vm.eng.screen.1 as f32;
        self.draws = 0;
        self.visits = 0;
        self.hits = 0;
        let theme = (!vm.eng.desktop_layout.regions.is_empty()).then(|| {
            self.console_bar.get_or_insert_with(|| ConsoleBarArt::from_game(vm)).theme(vm)
        });
        if self.console_bar_theme != theme {
            self.console_bar_theme = theme;
            self.gen = next_gen();
        }
        if self.atlas.y > ATLAS_SIZE * 3 / 4 {
            // atlas almost full: start over
            self.atlas.map.clear();
            self.atlas.x = 1;
            self.atlas.y = 1;
            self.atlas.row_h = 0;
            self.atlas.px.iter_mut().for_each(|b| *b = 0);
            self.atlas.dirty = true;
            self.gen = next_gen();
        }
        if let Some(d) = self.regions.iter().position(|r| r.nodes.iter().any(|n| n == "*")) {
            let r = &self.regions[d];
            (self.scale, self.ox, self.oy) = (r.scale, r.ox, r.oy);
        }
        let full = self.frame_clip(vm);
        if self.tooltip.is_none() {
            self.tooltip = Some(vm.eng.gos.iter().find_map(|go| {
                with_go(go, |g| (g.name == "Hover Tooltip").then(|| g.transform.clone())).flatten()
            }).unwrap_or_default());
        }
        self.regions.iter_mut().for_each(|r| r.drawn = false);
        let mut roots = vm.eng.canvases.iter().filter(|(_, tr)| {
            with_tr(tr, |t| t.parent.is_null()).unwrap_or(false) &&
                with_go(&go_of(tr), |g| g.active && !g.port_hidden).unwrap_or(false)
        }).cloned().collect::<Vec<_>>();
        if vm.eng.desktop_layout.console_hold {
            // console mode, L held: the menu list is drawn first, so the frame's corner bolts pass over its buttons
            roots.sort_by_key(|(_, tr)| !with_go(&go_of(tr), |g| g.name == "Features Canvas").unwrap_or(false));
        }
        let stats = std::env::var("CLR_EMITSTATS").is_ok();
        let sidebar_edge = crate::save_slots::covers_game_content(vm)
            .then(|| self.to_dev([vm.eng.desktop_layout.content_left(), 0.0])[0].floor() as i32);
        for (_, tr) in roots {
            let x = view_xf(vm, &tr);
            let (q0, t0) = (self.quads.len(), std::time::Instant::now());
            let mut clip = full;
            if let Some(edge) = sidebar_edge.filter(|_| !crate::save_slots::owns(&go_of(&tr))) {
                clip.x1 = clip.x1.min(edge);
            }
            self.draw_node(vm, &tr, x, clip, 0);
            if stats {
                let n = with_go(&go_of(&tr), |g| g.name.clone()).unwrap_or_default();
                crate::elog!("  racine {:<28} {:>5} quads {:>9.3?}", n, self.quads.len() - q0, t0.elapsed());
            }
        }
        self.uncover_selection(vm, full);
        for owner in std::mem::take(&mut self.bars) {
            self.draw_console_bar(vm, &owner);
        }
        if let (Some(edge), Some(junctions)) = (sidebar_edge, crate::save_slots::frame_junctions(vm)) {
            // The sidebar's top and bottom bolts bridge the seam, above the content frame.
            let clip = Clip { x0: full.x0.max(edge), ..full };
            for tr in junctions.iter().filter(|tr| !tr.is_null()) {
                self.draw_node(vm, tr, view_xf(vm, tr), clip, 1);
            }
        }
        if !crate::save_slots::is_open(vm) && !vm.at_desktop_start() {
            self.drawing_overlay = true;
            for (transform, position) in crate::motion::followers(vm) {
                self.draw_node(vm, &transform, position, full, 2);
            }
            self.drawing_overlay = false;
        }
        if !vm.eng.desktop_layout.console_modal {
            self.draw_dropdown(vm);
        }
        if let Some(tooltip) = self.tooltip.clone().filter(|tr| {
            !vm.eng.desktop_layout.console_modal && !crate::save_slots::choosing_save(vm)
                && !crate::input::offline_screen_visible(vm)
                && active_in_hierarchy(&go_of(tr))
                // the game hides a tooltip by parking it at (2000, 2000) with the text "Hi I am a dog": never pull it back
                && crate::ui::xf(vm, tr).origin[0] < 1999.0
        }) {
            let mut x = view_xf(vm, &tooltip);
            let (mx, my) = vm.eng.mouse;
            let width = vm.eng.desktop_layout.width();
            let (w, h) = (x.w * x.scale[0].abs(), x.h * x.scale[1].abs());
            // console mode zoomed in: only the top rows are on screen (y up: from vh - rows to vh)
            let rows = vm.eng.desktop_layout.console_view_h;
            let floor = if vm.eng.console.is_some() && rows > 0.0 && rows < self.vh { self.vh - rows } else { 0.0 };
            if vm.eng.desktop_panels && self.regions.is_empty() &&
                (0.0..width).contains(&mx) && (0.0..self.vh).contains(&my) &&
                vm.eng.invokes.iter().any(|v| v.method.as_ref() == "updateTooltip")
            {
                let place = |pointer: f32, length: f32, limit: f32| {
                    let origin = if pointer + 10.0 + length <= limit { pointer + 10.0 }
                        else { pointer - length - 10.0 };
                    origin.clamp(0.0, (limit - length).max(0.0))
                };
                x.origin = [place(mx, w, width) + w * x.pivot[0], floor + place(my - floor, h, self.vh - floor) + h * x.pivot[1]];
            }
            if vm.eng.console.is_some() && self.regions.is_empty() {
                // console mode: the tooltip (the tutorial's too, wherever the game put it) stays wholly inside the part of the
                // screen that is shown, its frame a few pixels off the edges
                const EDGE: f32 = 6.0;
                let (left, bottom) = (x.origin[0] - w * x.pivot[0], x.origin[1] - h * x.pivot[1]);
                x.origin = [left.clamp(EDGE, (width - w - EDGE).max(EDGE)) + w * x.pivot[0],
                    bottom.clamp(floor + EDGE, (self.vh - h - EDGE).max(floor + EDGE)) + h * x.pivot[1]];
            }
            let clip = if self.regions.is_empty() { full } else {
                Clip { x0: 0, y0: 0, x1: self.w as i32, y1: self.h as i32 }
            };
            self.drawing_overlay = true;
            self.draw_node(vm, &tooltip, x, clip, 2);
            self.drawing_overlay = false;
        }
        self.ahead.iter_mut().for_each(ReadAhead::read_wanted);
    }

    /// Paint the track as part of its own scroll block, within that block's inherited clip and draw order.
    fn draw_console_bar(&mut self, vm: &mut Vm, owner: &Value) {
        let Some(region) = vm.eng.desktop_layout.scrollbar_for(owner) else { return };
        let Some((track, handle)) = self.console_bar.as_ref().and_then(|style| style.snapshot(self.console_bar_theme?)) else { return };
        let [x0, y0, x1, y1] = region.track;
        let pan = vm.eng.desktop_layout.pans.get(&region.key).copied().unwrap_or(0.0);
        let (hy, hh) = region.grip(pan);
        let vh = self.vh;
        // the bar sits in the frame line, outside the scrolled part's own clip
        let clip = Clip { x0: 0, y0: 0, x1: self.w as i32, y1: self.h as i32 };
        let at = |top: f32, h: f32| Xf { origin: [x0, vh - top], scale: [1.0, 1.0], rot: 0.0, w: x1 - x0, h, pivot: [0.0, 1.0] };
        self.draw_image(vm, &at(y0, y1 - y0), &track, clip, false);
        self.draw_image(vm, &at(hy, hh), &handle, clip, false);
    }

    /// Emission + software rasterization into `fb`.
    pub fn render(&mut self, vm: &mut Vm, scale: f32, ox: f32, oy: f32) {
        self.emit_frame(vm, scale, ox, oy);
        let t = std::time::Instant::now();
        self.raster();
        self.t_raster = t.elapsed().as_secs_f32() * 1000.0;
    }

    /// Quad list of the frame; `t_emit` receives the time taken (ms). The GPU backends draw `self.quads`.
    pub fn emit_frame(&mut self, vm: &mut Vm, scale: f32, ox: f32, oy: f32) {
        let t = std::time::Instant::now();
        let undo = if vm.eng.motion.enabled {
            Some(crate::motion::present(vm, vm.eng.time + self.subframe_seconds))
        } else { None };
        self.emit(vm, scale, ox, oy);
        if let Some(undo) = undo { undo.apply(vm); }
        self.t_emit = t.elapsed().as_secs_f32() * 1000.0;
    }

    pub fn set_subframe_time(&mut self, seconds: f32) {
        self.subframe_seconds = f64::from(seconds.max(0.0));
    }

    /// Changes the device size without losing the textures and the glyph atlas (GPU backends keep no framebuffer).
    pub fn resize(&mut self, w: usize, h: usize, keep_fb: bool) {
        self.w = w;
        self.h = h;
        self.fb = if keep_fb { vec![0; w * h * 4] } else { vec![] };
    }

    fn draw_dropdown(&mut self, vm: &mut Vm) {
        let Some(popup) = crate::dropdown::popup(vm) else { return };
        let Some(mut text) = with_comp(&popup.caption, |c| {
            if let CK::Text(t) = &c.k { Some(TextSnap::from(t)) } else { None }
        }).flatten() else { return };
        let saved = (self.scale, self.ox, self.oy);
        if let Some(i) = crate::profile::region_at_game(&self.regions, popup.x + popup.width / 2.0, self.vh - popup.top) {
            let r = &self.regions[i];
            (self.scale, self.ox, self.oy) = (r.scale, r.ox, r.oy);
        }
        let clip = self.frame_clip(vm);
        let h = popup.row_height;
        let height = h * popup.rows as f32;
        let width = popup.width - popup.scrollbar_width();
        let mut x = Xf { origin: [popup.x, popup.top], scale: [1.0, 1.0], rot: 0.0, w: width, h, pivot: [0.0, 1.0] };
        self.quad(&x, [-1.0, -height - 1.0, popup.width + 2.0, height + 2.0], None, [0.0; 4], [0.12, 0.15, 0.17, 1.0], clip);
        text.align = 3;
        text.cached = None;
        for row in 0..popup.rows {
            let item = popup.first + row;
            x.origin = [popup.x, popup.top - row as f32 * h];
            let highlight = popup.cursor.unwrap_or(usize::MAX) == item;
            let color = if highlight { [1.0, 0.89, 0.52, 1.0] }
                else if popup.cursor.is_none() && popup.row_at(vm.eng.mouse) == Some(item) { [0.82, 0.90, 0.98, 1.0] }
                else if item == popup.selected { [0.90, 0.93, 0.95, 1.0] } else { [1.0; 4] };
            self.quad(&x, [0.0, -h, width, h], None, [0.0; 4], color, clip);
            text.text = crate::unity_api::opt_data(&popup.options[item], |o| o.text.clone()).unwrap_or_default();
            x.origin[0] += 5.0;
            x.w = width - 10.0;
            self.draw_text(vm, &Value::Null, &x, &text, clip);
        }
        if popup.scrollbar_width() > 0.0 {
            x.origin = [popup.x + width, popup.top];
            let bar = popup.scrollbar_width();
            let thumb_h = height * popup.rows as f32 / popup.options.len() as f32;
            let offset = height * popup.first as f32 / popup.options.len() as f32;
            self.quad(&x, [0.0, -height, bar, height], None, [0.0; 4], [0.88, 0.88, 0.88, 1.0], clip);
            self.quad(&x, [1.0, -offset - thumb_h, bar - 2.0, thumb_h], None, [0.0; 4], [0.36, 0.50, 0.62, 1.0], clip);
        }
        (self.scale, self.ox, self.oy) = saved;
    }

    /// Draws a node; nodes bound to a profile region (depth 1-2 below the root canvas) switch to that region's transform.
    fn draw_node(&mut self, vm: &mut Vm, tr: &Value, x: Xf, clip: Clip, depth: u8) {
        if self.regions.is_empty() || depth == 0 || depth > 2 {
            return self.draw_node_inner(vm, tr, x, clip, depth);
        }
        let go = go_of(tr);
        let name = with_go(&go, |g| g.name.clone()).unwrap_or_default();
        let path = if depth == 1 {
            name
        } else {
            let parent = with_tr(tr, |t| t.parent.clone()).unwrap_or(Value::Null);
            format!("{}/{name}", with_go(&go_of(&parent), |g| g.name.clone()).unwrap_or_default())
        };
        let Some(mut i) = self.regions.iter().position(|r| r.nodes.iter().any(|n| *n == path)) else {
            return self.draw_node_inner(vm, tr, x, clip, depth);
        };
        if !self.regions[i].visible {
            return;
        }
        let mut c = clip;
        if self.regions[i].follow {
            let (mx, my) = vm.eng.mouse;
            match crate::profile::region_at_game(&self.regions, mx, self.vh - my) {
                Some(j) => i = j,
                None => i = self.regions.iter().position(|r| r.nodes.iter().any(|n| n == "*")).unwrap_or(i),
            }
        } else {
            let d = self.regions[i].dest();
            c = Clip { x0: c.x0.max(d[0].floor() as i32), y0: c.y0.max(d[1].floor() as i32), x1: c.x1.min((d[0] + d[2]).ceil() as i32), y1: c.y1.min((d[1] + d[3]).ceil() as i32) };
        }
        let saved = (self.scale, self.ox, self.oy);
        let r = &self.regions[i];
        (self.scale, self.ox, self.oy) = (r.scale, r.ox, r.oy);
        let start = self.quads.len();
        self.draw_node_inner(vm, tr, x, c, depth);
        let (w, h) = (self.w as f32, self.h as f32);
        if self.quads[start..].iter().any(|q| q.p.iter().any(|p| p[0] >= 0.0 && p[1] >= 0.0 && p[0] < w && p[1] < h)) {
            self.regions[i].drawn = true;
        }
        (self.scale, self.ox, self.oy) = saved;
    }

    fn draw_node_inner(&mut self, vm: &mut Vm, tr: &Value, x: Xf, clip: Clip, depth: u8) {
        self.visits += 1;
        let go = go_of(tr);
        if crate::ui::menu_is_parked(vm, &go, &x) {
            return;
        }
        if vm.eng.desktop_layout.console && crate::desktop_layout::scroll_bar(&go) {
            return;
        }
        // containers above bound regions: their subtree mixes transforms that change without the game noticing
        let cacheable = self.regions.is_empty() || depth >= 2;
        let key = [x.origin[0], x.origin[1], x.scale[0], x.scale[1], x.rot, x.w, x.h, x.pivot[0], x.pivot[1], self.scale, self.ox, self.oy, vm.eng.desktop_layout.width(), vm.eng.desktop_layout.pan_stamp()];
        let ck = [clip.x0, clip.y0, clip.x1, clip.y1];
        let gen = self.gen;
        // valid cache?
        let hit = with_go(&go, |g| {
            if g.dirty || !cacheable {
                return None;
            }
            g.cache.as_ref().filter(|c| c.gen == gen && c.key == key && c.clip == ck).map(|c| (c.quads.clone(), c.bars.clone()))
        })
        .flatten();
        if let Some((q, bars)) = hit {
            self.bars.extend(bars.iter().cloned());
            self.hits += 1;
            self.quads.extend(q.iter().cloned());
            self.draws += q.len();
            return;
        }
        let (active, comps) = match with_go(&go, |g| (g.active && !g.port_hidden, g.comps.clone())) {
            Some(v) => v,
            None => return,
        };
        if !active {
            return;
        }
        let graphic_clip = self.graphic_clip(vm, tr, clip);
        let (start, bars_start, left_out) = (self.quads.len(), self.bars.len(), self.left_out);
        let mut child_clip = clip;
        // Selectable with ColorTint transition: state colour (Unity: normal / hover / press / select / disabled)
        // multiplied with its target graphic's. ponytail: instant change (Unity fades over 0.1 s), colorMultiplier ignored (1).
        let tint = comps.iter().find_map(|c| {
            with_comp(c, |k| match &k.k {
                CK::Sel(s) if k.enabled && s.transition == 1 => {
                    let st = if !s.interactable { 4 } else if same(&go, &vm.eng.ptr.pressed) { 2 } else if same(&go, &vm.eng.ptr.hover) { 1 } else { 0 };
                    Some((s.target_graphic.clone(), s.colors[st]))
                }
                _ => None,
            })
            .flatten()
        });
        let pushed = tint.is_some();
        if let Some(t) = tint {
            self.tints.push(t);
        }
        // Mask with showMaskGraphic = false: the node's image is used for clipping but not drawn (Unity)
        let hide_graphic = comps.iter().any(|c| with_comp(c, |k| k.enabled && matches!(k.k, CK::Mask { show_graphic: false })).unwrap_or(false));
        let focused_graphic = if same(&go, &vm.eng.focus) {
            comps.iter().find_map(|c| with_comp(c, |k| match &k.k {
                CK::Sel(s) if k.enabled && s.interactable && !s.target_graphic.is_null() =>
                    Some(s.target_graphic.clone()),
                _ => None,
            }).flatten()).or_else(|| comps.iter().find(|c| {
                with_comp(c, |k| k.enabled && matches!(k.k, CK::Image(_) | CK::RawImage(_))).unwrap_or(false)
            }).cloned())
        } else {
            None
        };
        for c in &comps {
            let enabled = with_comp(c, |k| k.enabled).unwrap_or(false);
            if !enabled {
                continue;
            }
            enum D {
                Img(ImageSnap),
                Txt(TextSnap),
                Mask,
                None,
            }
            let d = with_comp(c, |k| match &k.k {
                CK::Image(i) => D::Img(ImageSnap::from(i)),
                CK::RawImage(i) => D::Img(ImageSnap::from(i)),
                CK::Text(t) => D::Txt(TextSnap::from(t)),
                CK::Mask { .. } => D::Mask,
                _ => D::None,
            })
            .unwrap_or(D::None);
            match d {
                D::Img(_) if hide_graphic => {}
                D::Img(mut i) => {
                    if i.typ == 1 && vm.eng.desktop_layout.frameless(tr) {
                        i.color[3] = 0.0;
                    }
                    if let Some(m) = self.tint_for(c) {
                        (0..4).for_each(|k| i.color[k] *= m[k]);
                    }
                    let focused = focused_graphic.as_ref().is_some_and(|target| same(target, c));
                    self.draw_image(vm, &x, &i, graphic_clip, focused)
                }
                D::Txt(mut t) => {
                    if let Some(label) = vm.eng.desktop_layout.relabel(tr) {
                        t.text = label.to_string();
                    }
                    let tidy = vm.eng.desktop_layout.tidy_mode(tr);
                    tidy_text(&mut t.text, tidy);
                    let fits = vm.eng.desktop_layout.fits_text(tr);
                    t.whole_words = vm.eng.desktop_layout.console && (fits || !t.best_fit);
                    if fits {
                        t.best_fit = true;
                        t.min_size = (t.size * 3 / 4).max(1);
                        t.max_size = t.size;
                    }
                    if tidy == 5 {
                        t.hov = 1; // one line: long numbers make it smaller, they never wrap it
                    }
                    if vm.eng.desktop_layout.pc_resolutions {
                        if let Some(label) = crate::desktop_layout::pc_resolution_label(&t.text) {
                            t.text = label;
                        }
                    }
                    if let Some(m) = self.tint_for(c) {
                        (0..4).for_each(|k| t.color[k] *= m[k]);
                    }
                    self.draw_text(vm, c, &x, &t, graphic_clip)
                }
                D::Mask => {
                    let r = self.rect_aabb(&x, [-x.pivot[0] * x.w, -x.pivot[1] * x.h, x.w, x.h]);
                    child_clip = Clip { x0: child_clip.x0.max(r.x0), y0: child_clip.y0.max(r.y0), x1: child_clip.x1.min(r.x1), y1: child_clip.y1.min(r.y1) };
                }
                D::None => {}
            }
        }
        let mut children = with_tr(tr, |t| t.children.clone()).unwrap_or_default();
        if vm.eng.desktop_layout.console_hold {
            // console mode, L held: the menu list is the first thing drawn of the page, so the frame's own pieces (bolts,
            // corners) and the page lie over it like they lie over the player column
            children.sort_by_key(|ch| !with_go(&go_of(ch), |g| g.name == "Features Canvas").unwrap_or(false));
        }
        for ch in children {
            if self.tooltip.as_ref().is_some_and(|tooltip| same(tooltip, &ch)) || crate::motion::is_follower(vm, &ch) {
                continue;
            }
            let child = if self.drawing_overlay {
                with_tr(&ch, |t| crate::ui::child_xf(&x, t))
            } else {
                view_child_xf(vm, &x, &ch)
            };
            let cx = match child {
                Some(v) => v,
                None => continue,
            };
            let clip = if let Some([x0, y0, x1, y1]) = vm.eng.desktop_layout.clip_scroll_child(tr, &ch) {
                let a = self.to_dev([x0, self.vh - y0]);
                let b = self.to_dev([x1, self.vh - y1]);
                child_clip.intersect(Clip {
                    x0: a[0].floor() as i32, y0: a[1].floor() as i32,
                    x1: b[0].ceil() as i32, y1: b[1].ceil() as i32,
                })
            } else { child_clip };
            self.draw_node(vm, &ch, cx, clip, depth + 1);
        }
        if vm.eng.desktop_layout.console_hold && with_go(&go, |g| g.name == "Features Panel").unwrap_or(false) {
            // console mode, L held: the frame's corner bolts are a layer over the menu list (its buttons pass under them)
            for c in &comps {
                let image = with_comp(c, |k| match &k.k {
                    CK::Image(i) if k.enabled && i.typ == 1 => Some(ImageSnap::from(i)),
                    _ => None,
                }).flatten();
                let border = image.as_ref().and_then(|i| with_comp(&i.sprite, |k| match &k.k {
                    CK::Sprite(s) => Some(s.border[0].max(s.border[1]).max(s.border[2]).max(s.border[3])),
                    _ => None,
                }).flatten());
                if let (Some(i), Some(b)) = (image, border.filter(|b| *b > 0.0)) {
                    self.tex_suffix = Some(format!("#corners-{}", b as usize));
                    self.draw_image(vm, &x, &i, graphic_clip, false);
                    self.tex_suffix = None;
                }
            }
        }
        if self.console_bar_theme.is_some() && !self.drawing_overlay && vm.eng.desktop_layout.scrollbar_for(tr).is_some() {
            self.bars.push(tr.clone());
        }
        // the selection's highlight is drawn on its own image; a control whose graphic is a child (inventory and equipment
        // slots, toggles) gets a frame in the same colour instead, over its children
        let own_graphic = focused_graphic.as_ref().is_some_and(|g| comps.iter().any(|c| same(c, g)) && with_comp(g, |k| {
            k.enabled && matches!(&k.k, CK::Image(i) | CK::RawImage(i) if i.color[3] > 0.05 && !i.sprite.is_null())
        }).unwrap_or(false)) && with_go(&go, |g| g.name != "BadgeButton").unwrap_or(true); // (a black picture: gold on it is black)
        if same(&go, &vm.eng.focus) && !own_graphic {
            self.selection_frame(&x, graphic_clip);
        }
        if pushed {
            self.tints.pop();
        }
        // memorise the subtree, unless a picture of it is still missing
        let whole = self.left_out == left_out;
        with_go(&go, |g| {
            g.dirty = !whole;
            if cacheable && whole {
                g.cache = Some(Box::new(NodeCache { gen, key, clip: ck, quads: Rc::new(self.quads[start..].to_vec()), bars: self.bars[bars_start..].into() }));
            } else {
                g.cache = None;
            }
        });
    }

    /// The selection of a control that shows no highlight of its own (the cells of the grids, the check boxes): a white line between
    /// two dark ones, which stands out from the coloured frames of the game's cells, and a little of the highlight's gold inside.
    fn selection_frame(&mut self, x: &Xf, clip: Clip) {
        let px = 1.0 / (self.scale * x.scale[0].abs()).max(1e-3);
        let (l, b, w, h) = (-x.pivot[0] * x.w, -x.pivot[1] * x.h, x.w, x.h);
        self.quad(x, [l, b, w, h], None, [0.0; 4], [1.0, 0.85, 0.37, 0.25], clip);
        for (out, t, color) in [(2.0, 7.0, [0.1, 0.1, 0.1, 1.0]), (0.5, 4.0, [1.0, 1.0, 1.0, 1.0])] {
            let (l, b, w, h, t) = (l - out * px, b - out * px, w + 2.0 * out * px, h + 2.0 * out * px, t * px);
            for r in [[l, b, w, t], [l, b + h - t, w, t], [l, b, t, h], [l + w - t, b, t, h]] {
                self.quad(x, r, None, [0.0; 4], color, clip);
            }
        }
    }

    /// A picture may lie over the selection's highlight (the wishes, the Bottomless Pit): it then gets the frame, above that
    /// picture. Not under a window: presses reach the window.
    fn uncover_selection(&mut self, vm: &mut Vm, clip: Clip) {
        if vm.eng.focus.is_null() {
            return;
        }
        let transform = transform_of(&vm.eng.focus);
        let x = view_xf(vm, &transform);
        let bounds = |p: &[[f32; 2]; 4]| p.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, q| [b[0].min(q[0]), b[1].min(q[1]), b[2].max(q[0]), b[3].max(q[1])]);
        let (o, u, v) = self.corners(&x, [-x.pivot[0] * x.w, -x.pivot[1] * x.h, x.w, x.h]);
        let me = bounds(&[o, [o[0] + u[0], o[1] + u[1]], [o[0] + u[0] + v[0], o[1] + u[1] + v[1]], [o[0] + v[0], o[1] + v[1]]]);
        let share = |q: &Quad| {
            let b = bounds(&q.p);
            (b[2].min(me[2]) - b[0].max(me[0])).max(0.0) * (b[3].min(me[3]) - b[1].max(me[1])).max(0.0) / ((me[2] - me[0]) * (me[3] - me[1])).max(1.0)
        };
        let gold = |q: &Quad| q.col[0] == 1.0 && matches!((q.col[1], q.col[2]), (0.89, 0.52) | (0.85, 0.37));
        let hidden = match self.quads.iter().rposition(|q| gold(q) && share(q) > 0.01) {
            Some(at) => self.quads[at + 1..].iter().any(|q| q.tex > TEX_ATLAS && q.col[3] > 0.5 && share(q) > 0.6),
            None => true, // an image that is there only to be pressed
        };
        if hidden && !crate::focus::lost(vm) {
            self.selection_frame(&x, clip);
        }
    }

    fn tint_for(&self, comp: &Value) -> Option<[f32; 4]> {
        self.tints.iter().rev().find(|(t, _)| same(t, comp)).map(|t| t.1)
    }

    // ---------------------------------------------------------------- geometry
    fn projected_clip(&self, width: f32) -> Clip {
        Clip {
            x0: self.ox.round() as i32,
            y0: self.oy.round() as i32,
            x1: (self.ox + width * self.scale).round() as i32,
            y1: (self.oy + self.vh * self.scale).round() as i32,
        }
    }

    fn frame_clip(&self, vm: &Vm) -> Clip {
        let device = Clip { x0: 0, y0: 0, x1: self.w as i32, y1: self.h as i32 };
        match self.regions.as_slice() {
            [] => device.intersect(self.projected_clip(vm.eng.desktop_layout.width().max(vm.eng.screen.0 as f32))),
            [region] => {
                let [x, y, w, h] = region.dest();
                device.intersect(Clip { x0: x.round() as i32, y0: y.round() as i32, x1: (x + w).round() as i32, y1: (y + h).round() as i32 })
            }
            _ => device,
        }
    }

    fn graphic_clip(&self, vm: &Vm, tr: &Value, clip: Clip) -> Clip {
        if self.regions.is_empty() && !self.drawing_overlay {
            // A parent can contain both parked and projected children. Bound its
            // own graphics without clipping the independently placed children.
            // The tooltip overlay uses the existing frame clip for its entire subtree.
            clip.intersect(self.projected_clip(view_width(vm, tr)))
        } else {
            clip
        }
    }

    fn to_dev(&self, p: [f32; 2]) -> [f32; 2] {
        [self.ox + p[0] * self.scale, self.oy + (self.vh - p[1]) * self.scale]
    }

    fn corners(&self, x: &Xf, r: [f32; 4]) -> ([f32; 2], [f32; 2], [f32; 2]) {
        let (c, s) = rotation_axes(x.rot);
        let p = |lx: f32, ly: f32| {
            let (sx, sy) = (lx * x.scale[0], ly * x.scale[1]);
            self.to_dev([x.origin[0] + c * sx - s * sy, x.origin[1] + s * sx + c * sy])
        };
        let o = p(r[0], r[1]);
        let u = p(r[0] + r[2], r[1]);
        let v = p(r[0], r[1] + r[3]);
        (o, [u[0] - o[0], u[1] - o[1]], [v[0] - o[0], v[1] - o[1]])
    }

    fn rect_aabb(&self, x: &Xf, r: [f32; 4]) -> Clip {
        let (o, u, v) = self.corners(x, r);
        let xs = [o[0], o[0] + u[0], o[0] + v[0], o[0] + u[0] + v[0]];
        let ys = [o[1], o[1] + u[1], o[1] + v[1], o[1] + u[1] + v[1]];
        let mn = |a: &[f32; 4]| a.iter().cloned().fold(f32::MAX, f32::min);
        let mx = |a: &[f32; 4]| a.iter().cloned().fold(f32::MIN, f32::max);
        Clip { x0: mn(&xs).floor() as i32, y0: mn(&ys).floor() as i32, x1: mx(&xs).ceil() as i32, y1: mx(&ys).ceil() as i32 }
    }

    fn outside(&self, x: &Xf, r: [f32; 4], clip: Clip) -> bool {
        let b = self.rect_aabb(x, r);
        clip.x0 >= clip.x1 || clip.y0 >= clip.y1 || b.x1 < clip.x0 || b.x0 > clip.x1 || b.y1 < clip.y0 || b.y0 > clip.y1
    }

    /// Adds a quad: local rect `r`, texture + uv in sprite pixels (v up).
    #[allow(clippy::too_many_arguments)]
    fn quad(&mut self, x: &Xf, r: [f32; 4], tex: Option<&(u32, Rc<Tex>)>, uv: [f32; 4], col: [f32; 4], clip: Clip) {
        if r[2] == 0.0 || r[3] == 0.0 || col[3] <= 0.0 || clip.x0 >= clip.x1 || clip.y0 >= clip.y1 {
            return;
        }
        let (o, u, v) = self.corners(x, r);
        let p = [o, [o[0] + u[0], o[1] + u[1]], [o[0] + u[0] + v[0], o[1] + u[1] + v[1]], [o[0] + v[0], o[1] + v[1]]];
        // quick cull: completely outside the clip
        let xs = [p[0][0], p[1][0], p[2][0], p[3][0]];
        let ys = [p[0][1], p[1][1], p[2][1], p[3][1]];
        if xs.iter().cloned().fold(f32::MIN, f32::max) < clip.x0 as f32
            || xs.iter().cloned().fold(f32::MAX, f32::min) > clip.x1 as f32
            || ys.iter().cloned().fold(f32::MIN, f32::max) < clip.y0 as f32
            || ys.iter().cloned().fold(f32::MAX, f32::min) > clip.y1 as f32
        {
            return;
        }
        let (id, tuv) = match tex {
            Some((id, t)) => {
                let (tw, th) = (t.w as f32, t.h as f32);
                // sprite uv (v up) -> normalised, v down
                let (u0, u1) = (uv[0] / tw, uv[2] / tw);
                let (v0, v1) = ((th - uv[1]) / th, (th - uv[3]) / th);
                (*id, [[u0, v0], [u1, v0], [u1, v1], [u0, v1]])
            }
            None => (TEX_WHITE, [[0.0; 2]; 4]),
        };
        self.draws += 1;
        self.quads.push(Quad { p, uv: tuv, col, tex: id, nearest: false, clip: [clip.x0, clip.y0, clip.x1, clip.y1] });
    }

    fn tex_key(&self, key: String) -> String {
        match &self.tex_suffix { Some(suffix) => format!("{key}{suffix}"), None => key }
    }

    fn draw_image(&mut self, vm: &mut Vm, x: &Xf, im: &ImageSnap, clip: Clip, focused: bool) {
        let local = [-x.pivot[0] * x.w, -x.pivot[1] * x.h, x.w, x.h];
        if (im.color[3] <= 0.0 && !focused) || self.outside(x, local, clip) {
            if self.ahead.is_some() {
                if let Some((key, rect, ..)) = sprite(&im.sprite) {
                    let key = self.tex_key(key);
                    if rect[2] * rect[3] <= ReadAhead::PIXELS && !self.tex_ids.contains_key(&key) {
                        self.ahead.iter_mut().for_each(|ahead| ahead.ask(key.clone()));
                    }
                }
            }
            return;
        }
        let dir = vm.eng.assets_dir.clone();
        let (tex, rect, border, ppu) = match sprite(&im.sprite) {
            Some((key, r, b, p)) => {
                let key = self.tex_key(key);
                // a frame is part of the page and comes with it
                let large = r[2] * r[3] > ReadAhead::PIXELS && b.iter().all(|side| *side <= 0.0);
                if large && !self.tex_ids.contains_key(&key) && self.ahead.as_mut().is_some_and(|ahead| ahead.waits(&key)) {
                    self.left_out += 1;
                    return;
                }
                (self.tex(&dir, &key), r, b, p)
            }
            None => (None, [0.0; 4], [0.0; 4], 100.0),
        };
        if tex.is_none() && !im.sprite.is_null() {
            return;
        }
        let col = im.color;
        match (im.typ, &tex) {
            (1, Some(_)) if border.iter().any(|b| *b > 0.0) => {
                let k = 100.0 / ppu.max(1.0);
                let [bl, bb, br, bt] = [0, 1, 2, 3].map(|side| border_width(border[side] * k, self.scale * x.scale[side % 2].abs()));
                let (w, h) = (local[2], local[3]);
                let xs = [0.0, bl.min(w * 0.5), (w - br).max(w * 0.5), w];
                let ys = [0.0, bb.min(h * 0.5), (h - bt).max(h * 0.5), h];
                let us = [rect[0], rect[0] + border[0], rect[0] + rect[2] - border[2], rect[0] + rect[2]];
                let vs = [rect[1], rect[1] + border[1], rect[1] + rect[3] - border[3], rect[1] + rect[3]];
                for j in 0..3 {
                    for i in 0..3 {
                        if i == 1 && j == 1 && !im.fill_center {
                            continue;
                        }
                        let r = [local[0] + xs[i], local[1] + ys[j], xs[i + 1] - xs[i], ys[j + 1] - ys[j]];
                        let color = if focused && i == 1 && j == 1 {
                            [1.0, 0.89, 0.52, col[3]]
                        } else {
                            col
                        };
                        self.quad(x, r, tex.as_ref(), [us[i], vs[j], us[i + 1], vs[j + 1]], color, clip);
                    }
                }
            }
            (3, _) => {
                let a = im.fill_amount.clamp(0.0, 1.0);
                let (mut r, mut uv) = (local, [rect[0], rect[1], rect[0] + rect[2], rect[1] + rect[3]]);
                match im.fill_method {
                    0 => {
                        let wf = r[2] * a;
                        let uf = (uv[2] - uv[0]) * a;
                        if im.fill_origin == 1 {
                            r[0] += r[2] - wf;
                            uv[0] = uv[2] - uf;
                        } else {
                            uv[2] = uv[0] + uf;
                        }
                        r[2] = wf;
                    }
                    1 => {
                        let hf = r[3] * a;
                        let vf = (uv[3] - uv[1]) * a;
                        if im.fill_origin == 1 {
                            r[1] += r[3] - hf;
                            uv[1] = uv[3] - vf;
                        } else {
                            uv[3] = uv[1] + vf;
                        }
                        r[3] = hf;
                    }
                    _ => {}
                }
                self.quad(x, r, tex.as_ref(), uv, col, clip);
            }
            _ => {
                let mut r = local;
                if im.preserve_aspect && rect[2] > 0.0 && rect[3] > 0.0 {
                    let (ar, tr_) = (rect[2] / rect[3], r[2] / r[3]);
                    if ar > tr_ {
                        let nh = r[2] / ar;
                        r[1] += (r[3] - nh) * 0.5;
                        r[3] = nh;
                    } else {
                        let nw = r[3] * ar;
                        r[0] += (r[2] - nw) * 0.5;
                        r[2] = nw;
                    }
                }
                self.quad(x, r, tex.as_ref(), [rect[0], rect[1], rect[0] + rect[2], rect[1] + rect[3]], col, clip);
                if focused {
                    let inset = 3.0f32.min(r[2].min(r[3]) / 4.0);
                    let inside = [r[0] + inset, r[1] + inset, r[2] - 2.0 * inset, r[3] - 2.0 * inset];
                    self.quad(x, inside, None, [0.0; 4], [1.0, 0.85, 0.37, 0.48], clip);
                }
            }
        }
    }

    // ---------------------------------------------------------------- text
    fn glyph(&mut self, fid: usize, font: &fontdue::Font, ch: char, px: f32) -> Option<(f32, f32, f32, f32, fontdue::Metrics)> {
        let key = (fid, ch, (px * 10.0) as u32);
        if let Some(g) = self.atlas.map.get(&key) {
            return Some(*g);
        }
        let (m, bm) = font.rasterize(ch, px.max(1.0));
        if m.width == 0 || m.height == 0 {
            let g = (0.0, 0.0, 0.0, 0.0, m);
            self.atlas.map.insert(key, g);
            return Some(g);
        }
        let a = &mut self.atlas;
        if a.x + m.width + 1 > ATLAS_SIZE {
            a.x = 1;
            a.y += a.row_h + 1;
            a.row_h = 0;
        }
        if a.y + m.height + 1 > ATLAS_SIZE {
            return None;
        }
        for gy in 0..m.height {
            for gx in 0..m.width {
                let i = ((a.y + gy) * ATLAS_SIZE + a.x + gx) * 4;
                a.px[i] = 255;
                a.px[i + 1] = 255;
                a.px[i + 2] = 255;
                a.px[i + 3] = bm[gy * m.width + gx];
            }
        }
        let s = ATLAS_SIZE as f32;
        let g = (a.x as f32 / s, a.y as f32 / s, (a.x + m.width) as f32 / s, (a.y + m.height) as f32 / s, m);
        a.x += m.width + 1;
        a.row_h = a.row_h.max(m.height);
        a.dirty = true;
        a.map.insert(key, g);
        Some(g)
    }

    fn draw_text(&mut self, vm: &mut Vm, comp: &Value, x: &Xf, t: &TextSnap, clip: Clip) {
        if t.text.is_empty() || t.color[3] <= 0.0 || x.w <= 0.0 {
            return;
        }
        // vertical truncation area
        let tclip = if t.vov == 0 {
            let c = self.rect_aabb(x, [-x.pivot[0] * x.w, -x.pivot[1] * x.h, x.w, x.h]);
            Clip { x0: clip.x0.max(c.x0), y0: clip.y0.max(c.y0), x1: clip.x1.min(c.x1), y1: clip.y1.min(c.y1) }
        } else {
            clip
        };
        if tclip.x0 >= tclip.x1 || tclip.y0 >= tclip.y1 {
            return;
        }
        let key = text_key(t, x);
        let lay = match t.cached.as_ref().filter(|c| c.0 == key) {
            Some(c) => c.1.clone(),
            None => {
                let l = match self.layout_text(vm, x, t) {
                    Some(l) => Rc::new(l),
                    None => return,
                };
                let l2 = l.clone();
                with_comp(comp, |k| {
                    if let CK::Text(td) = &mut k.k {
                        td.layout = Some((key, l2));
                    }
                });
                l
            }
        };
        let dev_scale = self.scale * x.scale[1].abs();
        let (c, s) = rotation_axes(x.rot);
        // Truncate (Unity): a line after the first that does not fit in the rectangle is not drawn at all
        let first_line = lay.glyphs.first().map(|g| g.base_y);
        let bottom = -x.pivot[1] * x.h;
        for g in lay.glyphs.iter() {
            if t.vov == 0 && Some(g.base_y) != first_line && g.base_y - g.size * 0.25 < bottom - 0.5 {
                continue;
            }
            let (f, fid) = if g.bold { (&lay.fb, lay.fb_id) } else { (&lay.fr, lay.fr_id) };
            let px = g.size * dev_scale;
            if let Some((u0, v0, u1, v1, gm)) = self.glyph(fid, f, g.ch, px) {
                if gm.width == 0 {
                    continue;
                }
                let (lx, ly) = (g.pen * x.scale[0], g.base_y * x.scale[1]);
                let wp = [x.origin[0] + c * lx - s * ly, x.origin[1] + s * lx + c * ly];
                let dp = self.to_dev(wp);
                // placement measured against Unity (main screen 960x600, 10 text areas): x by floor, y by round, per glyph.
                // Tried and rejected: round/round (2x more differences), common offset fitted on the 1st glyph (round: +28 %, floor: +57 %).
                let gx = (dp[0] + gm.xmin as f32).floor();
                let gy = (dp[1] - gm.ymin as f32 - gm.height as f32).round();
                let (gw, gh) = (gm.width as f32, gm.height as f32);
                // a long text in a small window (the time away): the letters scrolled out of it cost as much as the others
                if gx + gw + 1.0 <= tclip.x0 as f32 || gx >= tclip.x1 as f32 || gy + gh <= tclip.y0 as f32 || gy >= tclip.y1 as f32 {
                    continue;
                }
                let n = if g.fake_bold { 2 } else { 1 };
                for i in 0..n {
                    let dx = i as f32;
                    self.draws += 1;
                    self.quads.push(Quad {
                        p: [[gx + dx, gy], [gx + dx + gw, gy], [gx + dx + gw, gy + gh], [gx + dx, gy + gh]],
                        uv: [[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
                        col: g.color,
                        tex: TEX_ATLAS,
                        nearest: true,
                        clip: [tclip.x0, tclip.y0, tclip.x1, tclip.y1],
                    });
                }
            }
        }
    }

    /// Preferred dimensions of a Text: (width without wrapping, height for `width`).
    pub fn measure_text_comp(&mut self, vm: &mut Vm, comp: &Value, width: Option<f32>) -> Option<(f32, f32)> {
        measure_text(vm, comp, width, 0)
    }

    fn layout_text(&mut self, vm: &mut Vm, x: &Xf, t: &TextSnap) -> Option<TextLayout> {
        let runs = parse_rich(&t.text, t.rich, t.color, t.size as f32, t.style & 1 != 0);
        let mut size = t.size as f32;
        let mut lines;
        let mut line_h;
        let (rw, rh) = (x.w, x.h);
        let font_reg = self.pick_font(vm, &t.font, false);
        let font_bold = self.pick_font(vm, &t.font, true);
        let (fr, fb) = match (&font_reg, &font_bold) {
            (Some(a), Some(b)) => (a.clone(), b.clone()),
            _ => return None,
        };
        let base_size = size;
        let broken = std::cell::Cell::new(false);
        let layout = |size_scale: f32, lines_out: &mut Vec<Vec<(usize, f32)>>, lh: &mut f32| {
            lines_out.clear();
            broken.set(false);
            let mut cur: Vec<(usize, f32)> = vec![];
            let mut cur_w = 0f32;
            let mut last_space: Option<usize> = None;
            let mut i = 0;
            while i < runs.len() {
                let r = &runs[i];
                if r.ch == '\n' {
                    lines_out.push(std::mem::take(&mut cur));
                    cur_w = 0.0;
                    last_space = None;
                    i += 1;
                    continue;
                }
                let f = if r.bold { &fb.1 } else { &fr.1 };
                let adv = f.metrics(r.ch, r.size * size_scale).advance_width.round(); // Unity (FreeType): whole-pixel advances
                if t.hov == 0 && r.ch != ' ' && cur_w + adv > rw + 0.01 && !cur.is_empty() {
                    if let Some(ls) = last_space {
                        let tail: Vec<(usize, f32)> = cur.split_off(ls + 1);
                        lines_out.push(std::mem::take(&mut cur));
                        cur = tail;
                        cur_w = cur.iter().map(|c| c.1).sum();
                        last_space = None;
                    } else {
                        broken.set(true);
                        lines_out.push(std::mem::take(&mut cur));
                        cur_w = 0.0;
                    }
                }
                cur.push((i, adv));
                cur_w += adv;
                if r.ch == ' ' {
                    last_space = Some(cur.len() - 1);
                }
                i += 1;
            }
            lines_out.push(cur);
            let m = fr.1.horizontal_line_metrics(base_size * size_scale).unwrap_or(fontdue::LineMetrics { ascent: base_size, descent: 0.0, line_gap: 0.0, new_line_size: base_size * 1.15 });
            // FreeType gives Unity whole-pixel line heights (Stat Breakdowns: 16 px per line, not 15.9).
            *lh = m.new_line_size.max(base_size * size_scale).round() * t.line_spacing;
        };
        lines = vec![];
        line_h = 0.0;
        layout(1.0, &mut lines, &mut line_h);
        if t.best_fit {
            let mut s = t.max_size as f32;
            let mut found = false;
            while s >= t.min_size as f32 {
                let k = s / t.size.max(1) as f32;
                layout(k, &mut lines, &mut line_h);
                if !(t.whole_words && broken.get()) && lines.len() as f32 * line_h <= rh + 0.01 && lines.iter().all(|l| l.iter().map(|c| c.1).sum::<f32>() <= rw + 0.01) {
                    size = s;
                    found = true;
                    break;
                }
                s -= 1.0;
            }
            if !found {
                size = t.min_size as f32;
                let k = size / t.size.max(1) as f32;
                layout(k, &mut lines, &mut line_h);
            }
        } else if t.whole_words && broken.get() {
            for s in (t.size * 3 / 4..t.size).rev() {
                layout(s as f32 / t.size as f32, &mut lines, &mut line_h);
                if !broken.get() {
                    size = s as f32;
                    break;
                }
            }
            if broken.get() {
                layout(1.0, &mut lines, &mut line_h);
            }
        }
        let k = size / t.size.max(1) as f32;
        let m = fr.1.horizontal_line_metrics(size).unwrap_or(fontdue::LineMetrics { ascent: size * 0.9, descent: -size * 0.2, line_gap: 0.0, new_line_size: size * 1.15 });
        // Truncate (Unity): a line is kept when its letters fit in the rectangle (the first always), and only the kept
        // lines are aligned, empty last lines included ("Toggle." on the Cards panel, Sellout Shop titles ending
        // with "\n", the three Gold Diggers GPS lines; compared with the original). Overflow aligns every line but
        // the empty last ones.
        let shown = if t.vov == 0 {
            let fit = ((rh - size + 0.5) / line_h).floor().max(0.0) as usize + 1;
            lines.len().min(fit)
        } else {
            lines.len() - lines.iter().rev().take_while(|l| l.is_empty()).count().min(lines.len().saturating_sub(1))
        };
        let block_h = shown as f32 * line_h;
        let (ha, va) = (t.align % 3, t.align / 3);
        let top = -x.pivot[1] * x.h + x.h;
        let left = -x.pivot[0] * x.w;
        let y0 = match va {
            0 => top,
            1 => top - (rh - block_h) * 0.5,
            _ => top - (rh - block_h),
        };
        let mut glyphs = vec![];
        for (li, line) in lines.iter().enumerate().take(if t.vov == 0 { shown } else { lines.len() }) {
            let lw: f32 = line.iter().map(|c| c.1).sum();
            // The space where a line wraps is not aligned; a space the text itself ends a line with is (Stat Breakdowns
            // labels "Modifier: " keep their gap before the right edge).
            let wrapped = line.last().is_some_and(|c| runs.get(c.0 + 1).is_some_and(|next| next.ch != '\n'));
            let lw = if wrapped && line.last().map(|c| runs[c.0].ch == ' ').unwrap_or(false) { lw - line.last().unwrap().1 } else { lw };
            let x0 = match ha {
                0 => left,
                1 => left + (rw - lw) * 0.5,
                _ => left + rw - lw,
            };
            let base_y = y0 - li as f32 * line_h - m.ascent.round();
            let mut pen = x0;
            for &(ri, adv) in line {
                let r = &runs[ri];
                if r.ch != ' ' && r.ch != '\t' {
                    let same_font = std::ptr::eq(&*fr.1, &*fb.1);
                    glyphs.push(LGlyph { pen, base_y, ch: r.ch, size: r.size * k, color: r.color, bold: r.bold, fake_bold: r.bold && same_font });
                }
                pen += adv;
            }
        }
        Some(TextLayout { glyphs, fr: fr.1.clone(), fb: fb.1.clone(), fr_id: fr.0, fb_id: fb.0 })
    }

    // ---------------------------------------------------------------- software backend
    /// Software rasterization, in horizontal bands over all cores (each pixel is independent;
    /// quad order is kept within each band, so the result is identical to single-threaded rendering).
    pub fn raster(&mut self) {
        let quads = std::mem::take(&mut self.quads);
        // textures resolved once (read-only during rasterization)
        let texs: Vec<Option<Rc<Tex>>> = quads.iter().map(|q| if q.tex >= 2 { self.tex_by_id(q.tex) } else { None }).collect();
        let (w, h) = (self.w, self.h);
        let ctx = Ctx { quads: &quads, texs: &texs, atlas: &self.atlas.px, w, h };
        let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 16).min(h.max(1));
        let band = h.div_ceil(n);
        std::thread::scope(|s| {
            for (bi, chunk) in self.fb.chunks_mut(band * w * 4).enumerate() {
                let ctx = &ctx;
                s.spawn(move || raster_band(ctx, chunk, bi * band));
            }
        });
        self.quads = quads;
    }

    pub fn save_png(&self, path: &str) {
        let f = std::fs::File::create(path).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(f), self.w as u32, self.h as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().unwrap();
        w.write_image_data(&self.fb).unwrap();
    }
}

pub struct NodeCache {
    pub gen: u32,
    pub key: [f32; 14],
    pub clip: [i32; 4],
    pub quads: Rc<Vec<Quad>>,
    /// the nodes of the subtree that own a console scroll bar (drawn after the whole page)
    pub bars: Rc<[Value]>,
}

pub struct LGlyph {
    pub pen: f32,
    pub base_y: f32,
    pub ch: char,
    pub size: f32,
    pub color: [f32; 4],
    pub bold: bool,
    pub fake_bold: bool,
}

pub struct TextLayout {
    pub glyphs: Vec<LGlyph>,
    pub fr: Rc<fontdue::Font>,
    pub fb: Rc<fontdue::Font>,
    pub fr_id: usize,
    pub fb_id: usize,
}

fn text_key(t: &TextSnap, x: &Xf) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = crate::vm::FxHasher::default();
    t.text.hash(&mut h);
    (t.size, t.style, t.best_fit, t.whole_words, t.min_size, t.max_size, t.align, t.rich, t.hov, t.vov).hash(&mut h);
    t.line_spacing.to_bits().hash(&mut h);
    for c in t.color {
        c.to_bits().hash(&mut h);
    }
    x.w.to_bits().hash(&mut h);
    x.h.to_bits().hash(&mut h);
    x.pivot[0].to_bits().hash(&mut h);
    x.pivot[1].to_bits().hash(&mut h);
    if let Value::Obj(o) = &t.font {
        (Rc::as_ptr(o) as usize).hash(&mut h);
    }
    h.finish()
}

struct ConsoleBarArt {
    track: Value,
    handle: Value,
    sprites: [Value; 3],
    theme_controller: Value,
}

impl ConsoleBarArt {
    fn from_game(vm: &Vm) -> Self {
        use crate::save_slots::{child, named_go};

        let menu = named_go(vm, "Augments Menu").unwrap_or_default();
        let track = child(&menu, "Scrollbar");
        let handle = child(&child(&track, "Sliding Area"), "Handle");
        let image = |go: &Value| {
            with_go(go, |g| g.comps.iter().find(|c| {
                with_comp(c, |c| matches!(c.k, CK::Image(_))).unwrap_or(false)
            }).cloned()).flatten().unwrap_or_default()
        };
        let sprites = ["ScrollBar", "ScrollBarDark", "ScrollBarGold"].map(|name| {
            vm.eng.keys.values().find(|asset| {
                with_comp(asset, |c| matches!(&c.k, CK::Sprite(s) if s.name == name)).unwrap_or(false)
            }).cloned().unwrap_or_default()
        });
        let theme_controller = crate::vm::field_ref(vm, "UIThemeController", "curTheme").and_then(|f| {
            vm.eng.user_comps.iter().find(|c| matches!(c, Value::Obj(obj) if obj.ty == f.0)).cloned()
        }).unwrap_or_default();
        Self { track: image(&track), handle: image(&handle), sprites, theme_controller }
    }

    fn theme(&self, vm: &Vm) -> i32 {
        crate::vm::field_ref(vm, "UIThemeController", "curTheme")
            .and_then(|f| crate::vm::read_field(&self.theme_controller, f)).map_or(0, |id| id.as_i32())
    }

    fn snapshot(&self, theme: i32) -> Option<(ImageSnap, ImageSnap)> {
        let sprite = &self.sprites[match theme { 1 => 1, 2 | 3 => 2, _ => 0 }];
        let image = |comp: &Value| with_comp(comp, |c| {
            let CK::Image(i) = &c.k else { return None };
            let mut snap = ImageSnap::from(i);
            if !sprite.is_null() {
                snap.sprite = sprite.clone();
            }
            Some(snap)
        }).flatten();
        image(&self.track).zip(image(&self.handle))
    }
}

struct ImageSnap {
    sprite: Value,
    color: [f32; 4],
    typ: i32,
    fill_center: bool,
    fill_method: i32,
    fill_amount: f32,
    fill_origin: i32,
    preserve_aspect: bool,
}
impl ImageSnap {
    fn from(i: &ImageD) -> ImageSnap {
        ImageSnap { sprite: i.sprite.clone(), color: i.color, typ: i.typ, fill_center: i.fill_center, fill_method: i.fill_method, fill_amount: i.fill_amount, fill_origin: i.fill_origin, preserve_aspect: i.preserve_aspect }
    }
}

struct TextSnap {
    text: String,
    font: Value,
    size: i32,
    style: i32,
    best_fit: bool,
    /// console mode: a word wider than its box makes the text smaller (down to 3/4) instead of breaking
    whole_words: bool,
    min_size: i32,
    max_size: i32,
    align: i32,
    rich: bool,
    hov: i32,
    vov: i32,
    line_spacing: f32,
    color: [f32; 4],
    cached: Option<(u64, Rc<TextLayout>)>,
}
impl TextSnap {
    fn from(t: &TextD) -> TextSnap {
        TextSnap { text: t.text.clone(), font: t.font.clone(), size: t.size, style: t.style, best_fit: t.best_fit, whole_words: false, min_size: t.min_size, max_size: t.max_size, align: t.align, rich: t.rich, hov: t.hov, vov: t.vov, line_spacing: t.line_spacing, color: t.color, cached: t.layout.clone() }
    }
}

pub fn load_png_bytes(b: &[u8]) -> Option<Tex> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(b));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let mut px = vec![255u8; w * h * 4];
    match info.color_type {
        png::ColorType::Rgba => px.copy_from_slice(&buf[..w * h * 4]),
        png::ColorType::Rgb => {
            for i in 0..w * h {
                px[i * 4..i * 4 + 3].copy_from_slice(&buf[i * 3..i * 3 + 3]);
            }
        }
        png::ColorType::Grayscale => {
            for i in 0..w * h {
                px[i * 4] = buf[i];
                px[i * 4 + 1] = buf[i];
                px[i * 4 + 2] = buf[i];
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for i in 0..w * h {
                px[i * 4] = buf[i * 2];
                px[i * 4 + 1] = buf[i * 2];
                px[i * 4 + 2] = buf[i * 2];
                px[i * 4 + 3] = buf[i * 2 + 1];
            }
        }
        _ => return None,
    }
    Some(Tex { w, h, px })
}

/// Width given to a frame's border of `w` units drawn at `scale` pixels per unit: at least one pixel (and a hair, for the
/// GPU's rounding), as a thinner line can fall between two rows of pixels and vanish.
fn border_width(w: f32, scale: f32) -> f32 {
    if w > 0.0 && scale > 0.0 { w.max(1.01 / scale) } else { w }
}

/// Sharp bilinear: an enlarged sprite keeps the hard edges of its pixels, blended over one screen pixel instead of the
/// whole texel, so the art does not blur. `texels` is the texel span of one screen pixel; at 1 or more (original size,
/// reduced) the position is unchanged and the sampling stays the plain bilinear of Unity. Same formula in the GPU shaders.
pub fn sharp_texel(p: f32, texels: f32) -> f32 {
    let b = texels.clamp(1e-5, 1.0);
    let t = p - 0.5 * b;
    let f = t - t.floor();
    t.floor() + 0.5 + ((f - (1.0 - b)) / b).clamp(0.0, 1.0)
}

fn sample(t: &Tex, u: f32, v: f32) -> [f32; 4] {
    let (x, y) = (u - 0.5, v - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let g = |ix: i32, iy: i32| -> [f32; 4] {
        let cx = ix.clamp(0, t.w as i32 - 1) as usize;
        let cy = iy.clamp(0, t.h as i32 - 1) as usize;
        let i = (cy * t.w + cx) * 4;
        [t.px[i] as f32 / 255.0, t.px[i + 1] as f32 / 255.0, t.px[i + 2] as f32 / 255.0, t.px[i + 3] as f32 / 255.0]
    };
    let (a, b, c, d) = (g(x0 as i32, y0 as i32), g(x0 as i32 + 1, y0 as i32), g(x0 as i32, y0 as i32 + 1), g(x0 as i32 + 1, y0 as i32 + 1));
    let mut o = [0.0; 4];
    for k in 0..4 {
        let top = a[k] + (b[k] - a[k]) * fx;
        let bot = c[k] + (d[k] - c[k]) * fx;
        o[k] = top + (bot - top) * fy;
    }
    o
}

fn parse_rich(s: &str, rich: bool, base: [f32; 4], size: f32, bold0: bool) -> Vec<Run> {
    let mut out = vec![];
    let mut colors = vec![base];
    let mut sizes = vec![size];
    let mut bold = bold0;
    let cs: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        if rich && cs[i] == '<' {
            if let Some(j) = cs[i..].iter().position(|c| *c == '>') {
                let tag: String = cs[i + 1..i + j].iter().collect();
                let t = tag.to_lowercase();
                let mut handled = true;
                if t == "b" {
                    bold = true;
                } else if t == "/b" {
                    bold = bold0;
                } else if t == "i" || t == "/i" {
                } else if t == "/color" {
                    if colors.len() > 1 {
                        colors.pop();
                    }
                } else if t == "/size" {
                    if sizes.len() > 1 {
                        sizes.pop();
                    }
                } else if let Some(v) = t.strip_prefix("color=") {
                    colors.push(parse_color(v, base));
                } else if let Some(v) = t.strip_prefix("size=") {
                    sizes.push(v.parse().unwrap_or(size));
                } else {
                    handled = false;
                }
                if handled {
                    i += j + 1;
                    continue;
                }
            }
        }
        // a tab is three spaces wide: the game writes two before a boss's name, just enough to clear its crown (20 pixels):
        // more would send long names to a second line
        let (ch, n) = if cs[i] == '\t' { (' ', 3) } else { (cs[i], 1) };
        out.extend((0..n).map(|_| Run { ch, color: *colors.last().unwrap(), bold, size: *sizes.last().unwrap() }));
        i += 1;
    }
    out
}

fn parse_color(v: &str, base: [f32; 4]) -> [f32; 4] {
    let named = match v {
        "red" => Some([1.0, 0.0, 0.0]),
        "green" => Some([0.0, 0.5, 0.0]),
        "blue" => Some([0.0, 0.0, 1.0]),
        "white" => Some([1.0, 1.0, 1.0]),
        "black" => Some([0.0, 0.0, 0.0]),
        "yellow" => Some([1.0, 0.92, 0.016]),
        "cyan" => Some([0.0, 1.0, 1.0]),
        "magenta" => Some([1.0, 0.0, 1.0]),
        "orange" => Some([1.0, 0.5, 0.0]),
        "grey" | "gray" => Some([0.5, 0.5, 0.5]),
        _ => None,
    };
    if let Some(c) = named {
        return [c[0], c[1], c[2], base[3]];
    }
    let h = v.trim_start_matches('#');
    let p = |a: usize| u8::from_str_radix(h.get(a..a + 2).unwrap_or("ff"), 16).unwrap_or(255) as f32 / 255.0;
    if h.len() >= 6 {
        [p(0), p(2), p(4), if h.len() >= 8 { p(6) * base[3] } else { base[3] }]
    } else {
        base
    }
}

/// Data shared read-only between the rasterization threads.
/// ponytail: `Rc<Tex>` is not `Sync`, but no counter is touched during rasterization (references only).
struct Ctx<'a> {
    quads: &'a [Quad],
    texs: &'a [Option<Rc<Tex>>],
    atlas: &'a [u8],
    w: usize,
    h: usize,
}
unsafe impl Sync for Ctx<'_> {}

/// Rasterizes all quads into rows `y_off .. y_off + fb.len()/(4w)`.
fn raster_band(c: &Ctx, fb: &mut [u8], y_off: usize) {
    for p in fb.chunks_exact_mut(4) {
        p[0] = 0;
        p[1] = 0;
        p[2] = 0;
        p[3] = 255;
    }
    let (w, rows) = (c.w, fb.len() / (4 * c.w));
    let (y_lo, y_hi) = (y_off as i32, (y_off + rows) as i32);
    for (qi, q) in c.quads.iter().enumerate() {
        let (o, u, v) = (q.p[0], [q.p[1][0] - q.p[0][0], q.p[1][1] - q.p[0][1]], [q.p[3][0] - q.p[0][0], q.p[3][1] - q.p[0][1]]);
        let xs = [q.p[0][0], q.p[1][0], q.p[2][0], q.p[3][0]];
        let ys = [q.p[0][1], q.p[1][1], q.p[2][1], q.p[3][1]];
        let bx0 = (xs.iter().cloned().fold(f32::MAX, f32::min).floor() as i32).max(q.clip[0]).max(0);
        let bx1 = (xs.iter().cloned().fold(f32::MIN, f32::max).ceil() as i32).min(q.clip[2]).min(c.w as i32);
        let by0 = (ys.iter().cloned().fold(f32::MAX, f32::min).floor() as i32).max(q.clip[1]).max(0).max(y_lo);
        let by1 = (ys.iter().cloned().fold(f32::MIN, f32::max).ceil() as i32).min(q.clip[3]).min(c.h as i32).min(y_hi);
        if bx0 >= bx1 || by0 >= by1 {
            continue;
        }
        let det = u[0] * v[1] - u[1] * v[0];
        if det.abs() < 1e-6 {
            continue;
        }
        let inv = [v[1] / det, -v[0] / det, -u[1] / det, u[0] / det];
        let tex: Option<&Tex> = c.texs[qi].as_deref();
        // texels per screen pixel (the shaders' fwidth), for sharp_texel
        let span = |k: usize, size: usize| {
            let (ds, dt) = (q.uv[1][k] - q.uv[0][k], q.uv[3][k] - q.uv[0][k]);
            ((ds * inv[0] + dt * inv[2]).abs() + (ds * inv[1] + dt * inv[3]).abs()) * size as f32
        };
        let boxes = tex.map(|t| [span(0, t.w), span(1, t.h)]);
        for py in by0..by1 {
            for px in bx0..bx1 {
                let (dx, dy) = (px as f32 + 0.5 - o[0], py as f32 + 0.5 - o[1]);
                let s = inv[0] * dx + inv[1] * dy;
                let t = inv[2] * dx + inv[3] * dy;
                if !(0.0..=1.0).contains(&s) || !(0.0..=1.0).contains(&t) {
                    continue;
                }
                let mut col = q.col;
                if q.tex != TEX_WHITE {
                    let uu = q.uv[0][0] + (q.uv[1][0] - q.uv[0][0]) * s + (q.uv[3][0] - q.uv[0][0]) * t;
                    let vv = q.uv[0][1] + (q.uv[1][1] - q.uv[0][1]) * s + (q.uv[3][1] - q.uv[0][1]) * t;
                    let tc = if q.tex == TEX_ATLAS {
                        let (tx, ty) = ((uu * ATLAS_SIZE as f32) as usize, (vv * ATLAS_SIZE as f32) as usize);
                        let i = (ty.min(ATLAS_SIZE - 1) * ATLAS_SIZE + tx.min(ATLAS_SIZE - 1)) * 4;
                        [1.0, 1.0, 1.0, c.atlas[i + 3] as f32 / 255.0]
                    } else if let (Some(tx), Some(b)) = (tex, boxes) {
                        sample(tx, sharp_texel(uu * tx.w as f32, b[0]), sharp_texel(vv * tx.h as f32, b[1]))
                    } else {
                        [1.0; 4]
                    };
                    col = [col[0] * tc[0], col[1] * tc[1], col[2] * tc[2], col[3] * tc[3]];
                }
                let a = col[3];
                if a <= 0.0 {
                    continue;
                }
                let i = ((py as usize - y_off) * w + px as usize) * 4;
                let d = &mut fb[i..i + 4];
                for k in 0..3 {
                    d[k] = (col[k] * 255.0 * a + d[k] as f32 * (1.0 - a)) as u8;
                }
            }
        }
    }
}

fn next_gen() -> u32 {
    static G: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
    G.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
mod sharp_tests {
    use super::sharp_texel;

    #[test]
    fn original_size_is_plain_bilinear_and_enlarged_pixels_stay_square() {
        for p in [0.0, 0.3, 1.5, 2.75, 9.99] {
            assert!((sharp_texel(p, 1.0) - p).abs() < 1e-5);
            assert!((sharp_texel(p, 2.0) - p).abs() < 1e-5);
        }
        // four screen pixels per texel: the inside of texel 2 reads its centre, only the screen pixel on an edge blends
        for p in [2.2, 2.5, 2.7, 2.8] {
            assert_eq!(sharp_texel(p, 0.25), 2.5);
        }
        assert!(sharp_texel(2.95, 0.25) > 2.5 && sharp_texel(2.95, 0.25) < 3.5);
        assert_eq!(sharp_texel(3.2, 0.25), 3.5);
    }
}

#[cfg(test)]
mod tests {
    use super::{border_width, parse_rich, ReadAhead};

    /// The one-unit line around a bar is still drawn on a small screen, and unchanged on a larger one.
    #[test]
    fn a_thin_border_covers_a_row_of_pixels() {
        for scale in [0.5, 544.0 / 600.0, 0.9973] { assert!(border_width(1.0, scale) * scale >= 1.0); }
        assert_eq!(border_width(1.0, 1.088), 1.0);
        assert_eq!(border_width(0.0, 0.5), 0.0);
    }

    /// A boss's name starts after its crown.
    #[test]
    fn a_tab_is_three_spaces_wide() {
        let line: String = parse_rich("<b>\t\tKING</b>", true, [0.0; 4], 14.0, false).iter().map(|r| r.ch).collect();
        assert_eq!(line, "      KING");
    }

    /// A page waits for its large picture without stopping, and draws on when the picture does not exist.
    #[test]
    fn a_page_waits_for_a_picture_only_until_it_was_read() {
        let mut ahead = ReadAhead::start().unwrap();
        ahead.ask("hidden".into());
        assert!(ahead.waits("no such picture"));
        ahead.read_wanted();
        let start = std::time::Instant::now();
        while ahead.waits("no such picture") {
            assert!(start.elapsed().as_secs() < 10, "never answered");
            std::thread::yield_now();
        }
        assert!(ahead.take("no such picture").is_none());
    }
}
