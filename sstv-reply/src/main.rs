//! sstv-reply: make a 320x256 SSTV reply picture.
//! Their call top-left, ours top-right, "REPORT TEXT" bottom-left, over a photo
//! from the QSSTV TX folder (or a plain gradient). Interactive TUI with a live
//! preview, or `--once` for a non-interactive render.

use ab_glyph::{point, Font, FontVec, PxScale, ScaleFont};
use image::{imageops, imageops::FilterType, Rgb, RgbImage};
use ratatui::{
    crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    layout::{Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph},
    Frame,
};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const W: u32 = 320;
const H: u32 = 256;
const SIZE: f32 = 30.0;
const MARGIN: f32 = 6.0;

const USAGE: &str = "\
sstv-reply [CALL [REPORT]]                         interactive TUI
sstv-reply --once CALL [REPORT] [-i IMAGE] [-t TEXT] [-o OUT]   render and exit

env: MYCALL (default: callsign saved by ft991A-tools), TX_DIR (default ~/qsstv/tx_sstv), FONT_FILE
TUI keys: Tab/Shift-Tab field, Up/Down image, Ctrl-R random image,
          Enter or Ctrl-S save, Esc quit";

struct Cfg {
    my: String,
    tx_dir: PathBuf,
    font: FontVec,
}

/// MYCALL, else the callsign saved by ft991A-tools in ft991a-ft8/callsign.
fn my_call() -> Option<String> {
    let saved = || {
        let base = env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config"));
        fs::read_to_string(base.join("ft991a-ft8/callsign")).ok()
    };
    env::var("MYCALL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(saved)
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
}

fn load_font() -> Result<FontVec, String> {
    let mut cands: Vec<String> = Vec::new();
    if let Ok(p) = env::var("FONT_FILE") {
        cands.push(p);
    }
    for p in [
        "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/liberation/LiberationSans-Bold.ttf",
    ] {
        cands.push(p.into());
    }
    for p in &cands {
        if let Ok(bytes) = fs::read(p) {
            if let Ok(f) = FontVec::try_from_vec(bytes) {
                return Ok(f);
            }
        }
    }
    Err("no usable bold font found; set FONT_FILE=/path/to/font.ttf".into())
}

fn gradient() -> RgbImage {
    RgbImage::from_fn(W, H, |_, y| {
        let t = y as f32 / (H - 1) as f32;
        let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
        Rgb([mix(0x0b, 0x12), mix(0x2a, 0x80), mix(0x5b, 0x6a)])
    })
}

/// Fit the photo inside 320x256, centred on black.
fn load_base(path: Option<&Path>) -> Result<RgbImage, String> {
    let Some(p) = path else { return Ok(gradient()) };
    let img = image::open(p).map_err(|e| format!("{}: {e}", p.display()))?.to_rgb8();
    let s = (W as f32 / img.width() as f32).min(H as f32 / img.height() as f32);
    let (nw, nh) = (
        ((img.width() as f32 * s).round() as u32).max(1),
        ((img.height() as f32 * s).round() as u32).max(1),
    );
    let small = imageops::resize(&img, nw, nh, FilterType::Lanczos3);
    let mut canvas = RgbImage::new(W, H);
    imageops::replace(&mut canvas, &small, ((W - nw) / 2) as i64, ((H - nh) / 2) as i64);
    Ok(canvas)
}

fn text_width(font: &FontVec, s: &str) -> f32 {
    let sf = font.as_scaled(PxScale::from(SIZE));
    s.chars().map(|c| sf.h_advance(sf.glyph_id(c))).sum()
}

fn draw_text(img: &mut RgbImage, font: &FontVec, s: &str, x: f32, y: f32, color: Rgb<u8>) {
    let scale = PxScale::from(SIZE);
    let sf = font.as_scaled(scale);
    let baseline = y + sf.ascent();
    let mut cx = x;
    for c in s.chars() {
        let id = sf.glyph_id(c);
        let glyph = id.with_scale_and_position(scale, point(cx, baseline));
        if let Some(o) = font.outline_glyph(glyph) {
            let b = o.px_bounds();
            o.draw(|gx, gy, cov| {
                let px = b.min.x as i32 + gx as i32;
                let py = b.min.y as i32 + gy as i32;
                if px >= 0 && py >= 0 && (px as u32) < W && (py as u32) < H {
                    let p = img.get_pixel_mut(px as u32, py as u32);
                    for i in 0..3 {
                        p[i] = (p[i] as f32 * (1.0 - cov) + color[i] as f32 * cov) as u8;
                    }
                }
            });
        }
        cx += sf.h_advance(id);
    }
}

fn outlined(img: &mut RgbImage, font: &FontVec, s: &str, x: f32, y: f32, fill: Rgb<u8>) {
    for dy in -2i32..=2 {
        for dx in -2i32..=2 {
            if dx * dx + dy * dy <= 5 {
                draw_text(img, font, s, x + dx as f32, y + dy as f32, Rgb([0, 0, 0]));
            }
        }
    }
    draw_text(img, font, s, x, y, fill);
}

fn compose(base: &RgbImage, cfg: &Cfg, call: &str, report: &str, text: &str) -> RgbImage {
    let mut img = base.clone();
    let white = Rgb([255, 255, 255]);
    let yellow = Rgb([255, 235, 0]);
    if !call.is_empty() {
        outlined(&mut img, &cfg.font, call, MARGIN, 0.0, white);
    }
    let w = text_width(&cfg.font, &cfg.my);
    outlined(&mut img, &cfg.font, &cfg.my, W as f32 - MARGIN - w, 0.0, white);
    let bottom = [report, text].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" ");
    if !bottom.is_empty() {
        let sf = cfg.font.as_scaled(PxScale::from(SIZE));
        outlined(&mut img, &cfg.font, &bottom, MARGIN, H as f32 - 4.0 - sf.height(), yellow);
    }
    img
}

fn list_images(dir: &Path, my: &str) -> Vec<PathBuf> {
    // file names cannot hold the "/" of a portable suffix
    let my = my.trim_end_matches("/P").trim_end_matches("/R").to_lowercase();
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter(|p| {
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
            matches!(ext.as_str(), "jpg" | "jpeg" | "png")
                && !name.starts_with("reply_")
                && !name.contains(&my) // already carries our call
        })
        .collect();
    v.sort();
    v
}

fn out_path(cfg: &Cfg, call: &str) -> PathBuf {
    let ts = chrono::Local::now().format("%Y%m%d_%H%M%S");
    cfg.tx_dir.join(format!("reply_{call}_{ts}.png"))
}

fn random_index(n: usize) -> usize {
    let t = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
    if n == 0 { 0 } else { (t as usize / 7) % n }
}

fn die(msg: &str) -> ! {
    eprintln!("{msg}");
    process::exit(1)
}

// ---------------------------------------------------------------- TUI

#[derive(PartialEq, Clone, Copy)]
enum Field {
    Call,
    Report,
    Text,
    Image,
}

struct App {
    cfg: Cfg,
    call: String,
    report: String,
    text: String,
    focus: Field,
    images: Vec<PathBuf>, // list index 0 = gradient, i>0 = images[i-1]
    sel: usize,
    base: RgbImage,
    preview: RgbImage,
    status: String,
    list_state: ListState,
}

impl App {
    fn refresh(&mut self) {
        self.preview = compose(&self.base, &self.cfg, &self.call, &self.report, &self.text);
    }

    fn select(&mut self, i: usize) {
        self.sel = i;
        self.list_state.select(Some(i));
        let path = if i == 0 { None } else { Some(self.images[i - 1].clone()) };
        match load_base(path.as_deref()) {
            Ok(b) => {
                self.base = b;
                self.status.clear();
            }
            Err(e) => {
                self.base = gradient();
                self.status = e;
            }
        }
        self.refresh();
    }

    fn save(&mut self) {
        if self.call.is_empty() {
            self.status = "enter their callsign first".into();
            return;
        }
        let out = out_path(&self.cfg, &self.call);
        self.status = match self.preview.save(&out) {
            Ok(()) => format!("saved {}", out.display()),
            Err(e) => format!("save failed: {e}"),
        };
    }

    fn field_mut(&mut self) -> Option<(&mut String, usize)> {
        match self.focus {
            Field::Call => Some((&mut self.call, 10)),
            Field::Report => Some((&mut self.report, 6)),
            Field::Text => Some((&mut self.text, 18)),
            Field::Image => None,
        }
    }

    fn cycle(&mut self, back: bool) {
        use Field::*;
        let order = [Call, Report, Text, Image];
        let i = order.iter().position(|f| *f == self.focus).unwrap();
        self.focus = order[(i + if back { 3 } else { 1 }) % 4];
    }

    fn key(&mut self, code: KeyCode, mods: KeyModifiers) -> bool {
        let ctrl = mods.contains(KeyModifiers::CONTROL);
        match code {
            KeyCode::Esc => return true,
            KeyCode::Char('c') if ctrl => return true,
            KeyCode::Char('s') if ctrl => self.save(),
            KeyCode::Enter => self.save(),
            KeyCode::Char('r') if ctrl => {
                let n = self.images.len();
                if n > 0 {
                    self.select(1 + random_index(n));
                }
            }
            KeyCode::Tab => self.cycle(false),
            KeyCode::BackTab => self.cycle(true),
            KeyCode::Up => {
                let n = self.images.len() + 1;
                self.select((self.sel + n - 1) % n);
            }
            KeyCode::Down => {
                let n = self.images.len() + 1;
                self.select((self.sel + 1) % n);
            }
            KeyCode::Backspace => {
                if let Some((s, _)) = self.field_mut() {
                    s.pop();
                    self.refresh();
                }
            }
            KeyCode::Char(c) if !ctrl => {
                let upper = self.focus == Field::Call || self.focus == Field::Report;
                if let Some((s, max)) = self.field_mut() {
                    if s.chars().count() < max && !c.is_control() {
                        s.push(if upper { c.to_ascii_uppercase() } else { c });
                        self.refresh();
                    }
                }
            }
            _ => {}
        }
        false
    }
}

fn field_box<'a>(title: &'a str, value: &'a str, active: bool) -> Paragraph<'a> {
    let style = if active { Style::default().fg(Color::Yellow) } else { Style::default() };
    let shown = if active { format!("{value}▏") } else { value.to_string() };
    Paragraph::new(shown).block(Block::default().borders(Borders::ALL).title(title).border_style(style))
}

fn ui(f: &mut Frame, app: &mut App) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(34), Constraint::Min(20)])
        .split(f.area());
    let left = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Min(4),
            Constraint::Length(3),
        ])
        .split(cols[0]);

    f.render_widget(field_box(" Their call ", &app.call, app.focus == Field::Call), left[0]);
    f.render_widget(field_box(" Report ", &app.report, app.focus == Field::Report), left[1]);
    f.render_widget(field_box(" Text ", &app.text, app.focus == Field::Text), left[2]);

    let mut items = vec![ListItem::new("(plain gradient)")];
    for p in &app.images {
        items.push(ListItem::new(p.file_name().and_then(|n| n.to_str()).unwrap_or("?").to_string()));
    }
    let style = if app.focus == Field::Image { Style::default().fg(Color::Yellow) } else { Style::default() };
    let list = List::new(items)
        .block(Block::default().borders(Borders::ALL).title(" Photo ").border_style(style))
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED));
    f.render_stateful_widget(list, left[3], &mut app.list_state);

    let help = if app.status.is_empty() {
        "Enter save  ^R random  Esc quit".to_string()
    } else {
        app.status.clone()
    };
    f.render_widget(Paragraph::new(help).block(Block::default().borders(Borders::ALL)), left[4]);

    // Preview: half-block pixels, 320:256 aspect.
    let area = cols[1];
    let block = Block::default().borders(Borders::ALL).title(format!(" {W}x{H} preview "));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let pw = (inner.width as u32).min(inner.height as u32 * 2 * W / H).max(2) & !1;
    let ph = (pw * H / W).max(2) & !1;
    let small = imageops::resize(&app.preview, pw, ph, FilterType::Triangle);
    let lines: Vec<Line> = (0..ph / 2)
        .map(|r| {
            Line::from(
                (0..pw)
                    .map(|x| {
                        let t = small.get_pixel(x, r * 2);
                        let b = small.get_pixel(x, r * 2 + 1);
                        Span::styled("▀", Style::default().fg(Color::Rgb(t[0], t[1], t[2])).bg(Color::Rgb(b[0], b[1], b[2])))
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
}

fn run_tui(cfg: Cfg, call: String, report: String) {
    let images = list_images(&cfg.tx_dir, &cfg.my);
    let mut app = App {
        cfg,
        call,
        report,
        text: "TNX 73".into(),
        focus: Field::Call,
        images,
        sel: 0,
        base: gradient(),
        preview: gradient(),
        status: String::new(),
        list_state: ListState::default(),
    };
    let n = app.images.len();
    app.select(if n > 0 { 1 + random_index(n) } else { 0 });

    let mut term = ratatui::init();
    loop {
        if term.draw(|f| ui(f, &mut app)).is_err() {
            break;
        }
        match event::poll(Duration::from_millis(250)) {
            Ok(true) => {
                if let Ok(Event::Key(k)) = event::read() {
                    if k.kind == KeyEventKind::Press && app.key(k.code, k.modifiers) {
                        break;
                    }
                }
            }
            Ok(false) => {}
            Err(_) => break,
        }
    }
    ratatui::restore();
}

// ---------------------------------------------------------------- CLI

fn main() {
    let mut args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return;
    }
    let once = args.first().map(|a| a == "--once").unwrap_or(false);
    if once {
        args.remove(0);
    }

    let home = env::var("HOME").unwrap_or_default();
    let cfg = Cfg {
        my: my_call().unwrap_or_else(|| die("no callsign: set MYCALL, or save one with ft8cq --set-call YOURCALL")),
        tx_dir: env::var("TX_DIR").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(home).join("qsstv/tx_sstv")),
        font: load_font().unwrap_or_else(|e| die(&e)),
    };

    let (mut img, mut text, mut out) = (None::<String>, "TNX 73".to_string(), None::<String>);
    let mut pos: Vec<String> = Vec::new();
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-i" => img = it.next(),
            "-t" => text = it.next().unwrap_or_default(),
            "-o" => out = it.next(),
            _ => pos.push(a),
        }
    }
    let call = pos.first().map(|s| s.to_uppercase()).unwrap_or_default();
    let report = pos.get(1).cloned().unwrap_or_default();

    if !once {
        run_tui(cfg, call, report);
        return;
    }
    if call.is_empty() {
        die(USAGE);
    }
    let path = img.map(PathBuf::from).or_else(|| {
        let l = list_images(&cfg.tx_dir, &cfg.my);
        (!l.is_empty()).then(|| l[random_index(l.len())].clone())
    });
    let base = load_base(path.as_deref()).unwrap_or_else(|e| die(&e));
    let result = compose(&base, &cfg, &call, &report, &text);
    let out = out.map(PathBuf::from).unwrap_or_else(|| out_path(&cfg, &call));
    result.save(&out).unwrap_or_else(|e| die(&format!("save failed: {e}")));
    println!("{}", out.display());
}
