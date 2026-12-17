//! Oxid's settings: a Liquid Glass dock for WinRust. Drawn with rust-glass over the user's wallpaper.
//!
//! Every change is written at once to %ProgramData%\WinRust (glass.txt, icon-size.txt and the accent in colors.txt);
//! the bar re-reads those files every second and repaints, so the dock changes while the slider moves.
//!
//!   oxid-settings --welcome             opens on the welcome page (the bar does this once, after a first install)
//!   oxid-settings --shot <file.png>     draws the window into a picture instead of opening it (with --welcome: that page)
//!                                       --page <0..2> picks the page of the settings, --tall <height> a taller window
#![windows_subsystem = "windows"]

#[macro_use]
extern crate winrust_common;

use rust_glass::prelude::*;
use winrust_common::style::{self as st, GlassCfg};

mod welcome; // the first-run page

/// The accent colours of macOS, as `colors.txt` writes them.
const ACCENTS: [(&str, &str, u32); 8] = [
    ("Синий", "Blue", 0x0A84FF),
    ("Фиолетовый", "Purple", 0xBF5AF2),
    ("Розовый", "Pink", 0xFF375F),
    ("Красный", "Red", 0xFF453A),
    ("Оранжевый", "Orange", 0xFF9F0A),
    ("Жёлтый", "Yellow", 0xFFD60A),
    ("Зелёный", "Green", 0x30D158),
    ("Графитовый", "Graphite", 0x8E8E93),
];

struct Glass {
    cfg: GlassCfg,
    tint: f32,
    clarity: f32,
    appearance: usize,
    search: usize,
    fill: usize,
    float: usize,
    apps: Vec<String>,
    seen: Vec<(String, String)>,
    frame: u32,
    round: f32,
    font: usize,
    icon: usize,
    accent: usize,
    wall: Option<(u32, u32, Vec<u8>)>,
    wall_id: Option<ImageId>,
    logo_id: Option<ImageId>,
    wall_size: (f32, f32),
    page: usize,
    /// The welcome page is up instead of the settings.
    welcome: bool,
}

fn hex(c: u32) -> Color {
    Color::hex(c)
}

fn colors_path() -> Option<std::path::PathBuf> {
    std::env::var_os("ProgramData").map(|p| std::path::PathBuf::from(p).join("WinRust").join("colors.txt"))
}

/// The accent now in colors.txt, as an index into ACCENTS (blue when unset or another colour).
fn read_accent() -> usize {
    let t = colors_path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    t.split(['\n', ';'])
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| k.trim() == "accent")
        .and_then(|(_, v)| u32::from_str_radix(v.trim(), 16).ok())
        .and_then(|v| ACCENTS.iter().position(|a| a.2 == v))
        .unwrap_or(0)
}

/// Writes the accent into colors.txt, keeping any other colour the user set there.
fn write_accent(i: usize) {
    let Some(p) = colors_path() else { return };
    let old = std::fs::read_to_string(&p).unwrap_or_default();
    let mut lines: Vec<String> = old.lines().filter(|l| !l.trim_start().starts_with("accent=") && !l.trim().is_empty()).map(str::to_string).collect();
    if i != 0 {
        lines.push(format!("accent={:06X}", ACCENTS[i].2));
    }
    let _ = std::fs::create_dir_all(p.parent().unwrap());
    if lines.is_empty() {
        let _ = std::fs::remove_file(p);
    } else {
        let _ = std::fs::write(p, lines.join("\n") + "\n");
    }
}

/// The accents as a row of round swatches; a click picks one.
fn swatches(ui: &mut Ui, accent: &mut usize) {
    for (i, (ru, en, c)) in ACCENTS.iter().enumerate() {
        let r = ui.allocate_response(vec2(30.0, 30.0), Sense::Click);
        if r.clicked() {
            *accent = i;
        }
        let col = hex(*c);
        let mut p = ui.painter();
        p.fill(r.rect.shrink(3.0), Corner::Capsule, col);
        if i == *accent {
            p.stroke(r.rect, Corner::Capsule, 2.0, Color::WHITE.alpha(0.9));
            p.icon(r.rect.center(), 14.0, Icon::Check, Color::WHITE);
        }
        r.on_hover_text(ui, t!(*ru, *en));
    }
}

/// Oxid's ring, as RGBA.
fn logo() -> Option<(u32, u32, Vec<u8>)> {
    let img = image::load_from_memory(include_bytes!("../oxid.png")).ok()?.to_rgba8();
    Some((img.width(), img.height(), img.into_raw()))
}

/// The desktop wallpaper, scaled down, as RGBA: the glass of this window bends it.
fn wallpaper() -> Option<(u32, u32, Vec<u8>)> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETDESKWALLPAPER, SystemParametersInfoW};
    if std::env::var_os("OXID_PLAIN").is_some() {
        return None; // for screenshots: the gradient instead of somebody's wallpaper
    }
    let mut buf = [0u16; 520];
    unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, buf.as_mut_ptr() as _, 0) };
    let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
    let mut path = String::from_utf16_lossy(&buf[..n]);
    if path.is_empty() || !std::path::Path::new(&path).is_file() {
        // the copy Windows keeps of the current wallpaper
        path = std::env::var("APPDATA").ok()? + r"\Microsoft\Windows\Themes\TranscodedWallpaper";
    }
    let bytes = std::fs::read(&path).ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    let img = img.resize(1600, 1600, image::imageops::FilterType::Triangle).to_rgba8();
    Some((img.width(), img.height(), img.into_raw()))
}

impl Glass {
    fn load() -> Self {
        let mut cfg = st::glass_cfg();
        // sizes never set apart yet: shown as the nearest of the ones offered to what the dock has now
        let old = 22.0 + 16.0 * st::icon_size() as f32 / 100.0;
        let height = st::dock_sizes(cfg.icon, cfg.dock, old).1;
        let icon = st::nearest_size(&st::DOCK_ICONS, if cfg.icon > 0 { cfg.icon as f32 } else { old });
        cfg.dock = st::DOCK_HEIGHTS[st::nearest_size(&st::DOCK_HEIGHTS, height)];
        Glass {
            tint: cfg.tint as f32 / 100.0,
            clarity: cfg.clarity as f32 / 100.0,
            appearance: (cfg.appearance as usize).min(2),
            search: [0, 2, 1][(cfg.search as usize).min(2)], // shown as Off, Icon, Pill
            fill: cfg.fill as usize,
            float: if cfg.float { 2 } else if cfg.shelf { 0 } else { 1 }, // shown as Notch, Hides, Stays
            apps: st::dock_apps(),
            seen: st::dock_seen(),
            frame: 0,
            round: cfg.round as f32 / 100.0,
            font: cfg.font as usize,
            icon,
            accent: read_accent(),
            cfg,
            wall: wallpaper(),
            wall_id: None,
            logo_id: None,
            wall_size: (16.0, 9.0),
            page: 0,
            welcome: false,
        }
    }

    fn save(&mut self) {
        self.cfg.tint = (self.tint * 100.0).round() as u8;
        self.cfg.clarity = (self.clarity * 100.0).round() as u8;
        self.cfg.appearance = self.appearance as u8;
        self.cfg.search = [0, 2, 1][self.search.min(2)];
        self.cfg.fill = self.fill == 1;
        self.cfg.float = self.float == 2;
        self.cfg.shelf = self.float != 1;
        self.cfg.round = (self.round * 100.0).round() as u8;
        self.cfg.font = self.font as u8;
        self.cfg.icon = st::DOCK_ICONS[self.icon];
        if let Some(p) = st::glass_file() {
            let _ = std::fs::create_dir_all(p.parent().unwrap());
            let _ = std::fs::write(p, st::glass_text(&self.cfg));
        }
    }

    /// Dark glass, as the settings (or Windows) have it.
    fn dark(&self) -> bool {
        match self.appearance {
            0 => false,
            1 => true,
            _ => !st::mac_light(),
        }
    }

    /// The glass of the dock with these settings, as liquid.rs in the bar makes it: rust-glass's REGULAR glass,
    /// moving towards its CLEAR glass as the clarity rises.
    fn dock_material(&self) -> Material {
        let (r, c, t) = (Material::REGULAR, Material::CLEAR, self.clarity * 0.85);
        let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
        Material {
            refraction: mix(r.refraction, c.refraction, t),
            depth: mix(r.depth, c.depth, t),
            outer_refraction: mix(r.outer_refraction, c.outer_refraction, t),
            dispersion: mix(r.dispersion, c.dispersion, t),
            blur: mix(r.blur * 1.25, c.blur, t),
            light_range: (mix(r.light_range.0, c.light_range.0, t), 1.0),
            dark_range: (mix(r.dark_range.0, c.dark_range.0, t), mix(r.dark_range.1, c.dark_range.1, t * 0.6)),
            saturation: mix(r.saturation, c.saturation, t),
            rim: mix(r.rim, c.rim, t),
            inner_glow: mix(r.inner_glow, c.inner_glow, t),
            inner_shadow: mix(r.inner_shadow, c.inner_shadow, t),
            shadow: 0.0,
            light_spill: 0.0,
            ..r
        }
    }

    /// A small dock over the wallpaper that follows the settings as they change: Start, the search pill, apps.
    fn preview(&self, ctx: &mut Context, area: Rect) {
        let n = 6;
        let (icon, h) = st::dock_sizes(st::DOCK_ICONS[self.icon], self.cfg.dock, 0.0);
        let cell = icon + 18.0;
        let search = [0.0, 40.0, 150.0][self.search.min(2)];
        let pill = self.search == 2;
        let tv = if self.cfg.taskview { 40.0 } else { 0.0 };
        let w = 12.0 + cell + search + tv + 29.0 + cell * n as f32 + 12.0;
        let dock = Rect::from_center_size(vec2(area.center().x, area.max.y - h / 2.0 - 22.0), vec2(w, h));
        let radius = (h / 2.0) * (0.12 + 0.88 * self.round);
        ctx.theme.glass_tint = self.tint;
        let dark = self.dark();
        ctx.theme.dark = dark;
        let ink = if dark { Color::WHITE } else { Color::gray(0.1) };
        let accent = hex(ACCENTS[self.accent].2);
        let colors = [accent, Color::ORANGE, Color::GREEN, Color::PINK, Color::INDIGO, Color::TEAL];
        let icons = [Icon::Folder, Icon::Mail, Icon::Music, Icon::Photo, Icon::Calendar, Icon::Gear];
        let dots = self.cfg.dots;
        Panel::new("preview-dock", dock).corner(Corner::Radius(radius)).material(self.dock_material()).padding(0.0).show(ctx, |ui| {
            let mut p = ui.painter();
            let mid = dock.center().y;
            let mut x = dock.min.x + 12.0;
            p.icon(vec2(x + cell / 2.0, mid), icon * 0.6, Icon::Grid, ink.alpha(0.9));
            x += cell;
            if pill {
                let r = rect(x + 8.0, dock.min.y + 6.0, search - 8.0, h - 12.0);
                p.fill(r, Corner::Capsule, Color::WHITE.alpha(if dark { 0.1 } else { 0.5 }));
                p.icon(vec2(r.min.x + 18.0, mid), 13.0, Icon::Search, ink.alpha(0.6));
            } else if search > 0.0 {
                p.icon(vec2(x + search / 2.0, mid), 16.0, Icon::Search, ink.alpha(0.9));
            }
            x += search;
            if tv > 0.0 {
                p.icon(vec2(x + tv / 2.0, mid), 17.0, Icon::Layers, ink.alpha(0.9));
                x += tv;
            }
            p.fill(rect(x + 14.0, dock.min.y + 13.0, 1.0, h - 26.0), Corner::Radius(0.0), ink.alpha(0.2));
            x += 29.0;
            for i in 0..n {
                let cx = x + cell * (i as f32 + 0.5);
                if i == 1 {
                    p.fill(rect(cx - cell / 2.0 + 4.0, dock.min.y + 3.0, cell - 8.0, h - 6.0), Corner::Radius(9.0), ink.alpha(0.13));
                }
                let r = Rect::from_center_size(vec2(cx, mid - 1.0), vec2(icon, icon));
                p.gradient(r, icon * 0.23, colors[i].lerp(Color::WHITE, 0.18), colors[i], vec2(0.0, 1.0));
                p.icon(r.center(), icon * 0.5, icons[i], Color::WHITE);
                if dots && i < 3 {
                    let lw = if i == 1 { 14.0 } else { 5.0 };
                    p.fill(Rect::from_center_size(vec2(cx, dock.max.y - 3.5), vec2(lw, 2.0)), Corner::Capsule, ink.alpha(if i == 1 { 0.8 } else { 0.46 }));
                }
            }
        });
        ctx.theme.dark = true;
    }
}

impl App for Glass {
    fn setup(&mut self, ctx: &mut Context) {
        ctx.theme.dark = true;
        ctx.theme.accent = hex(ACCENTS[self.accent].2);
        if let Some((w, h, px)) = self.wall.take() {
            self.wall_size = (w as f32, h as f32);
            self.wall_id = Some(ctx.add_image(w, h, px));
        }
        if let Some((w, h, px)) = logo() {
            self.logo_id = Some(ctx.add_image(w, h, px));
        }
    }

    fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
        let screen = ctx.screen;
        ctx.theme.dark = true;
        ctx.theme.accent = hex(ACCENTS[self.accent].2);
        // the wallpaper, cropped to fill the window
        match self.wall_id {
            Some(id) => {
                let (iw, ih) = self.wall_size;
                let s = screen.expand(64.0);
                let (sw, sh) = (s.width(), s.height());
                let (u, v) = if iw / ih > sw / sh { ((sw / sh) * ih / iw, 1.0) } else { (1.0, (sh / sw) * iw / ih) };
                let uv = rect((1.0 - u) / 2.0, (1.0 - v) / 2.0, u, v);
                ctx.background().image(s, 0.0, id, uv, Color::WHITE);
            }
            None => ctx.background().gradient(screen.expand(64.0), 0.0, hex(0x2A7F8C), hex(0xD07A2C), vec2(0.5, 0.5)), // the ring's own teal and amber
        }

        let before = (self.cfg, self.tint, self.clarity, self.appearance, self.round, self.font, self.icon, self.accent, self.search, self.fill, self.float);
        if self.welcome {
            self.welcome(ctx);
        } else {
            self.settings(ctx);
        }
        if before != (self.cfg, self.tint, self.clarity, self.appearance, self.round, self.font, self.icon, self.accent, self.search, self.fill, self.float) {
            if before.7 != self.accent {
                write_accent(self.accent);
            }
            self.save();
        }
    }
}

impl Glass {
    /// The settings: a sidebar, the page it picks and the dock's preview under it.
    fn settings(&mut self, ctx: &mut Context) {
        let screen = ctx.screen;
        // the sidebar
        let side = rect(16.0, 16.0, 200.0, screen.height() - 32.0);
        Panel::new("side", side).padding(14.0).show(ctx, |ui| {
            ui.space(6.0);
            if let Some(id) = self.logo_id {
                ui.image(id, vec2(54.0, 54.0), 0.0);
                ui.space(8.0);
            }
            ui.heading("Oxid");
            ui.secondary(t!("Liquid Glass для WinRust", "Liquid Glass for WinRust"));
            ui.space(14.0);
            nav_list(ui, &mut self.page, &[(Icon::Drop, t!("Оформление", "Appearance")), (Icon::Grid, t!("Док", "Dock")), (Icon::Home, t!("Пуск и часы", "Start & Clock"))]);
            ui.space(10.0);
            if ui.link(t!("Приветствие", "Welcome page")).clicked() {
                self.welcome = true;
            }
        });

        let main = Rect { min: vec2(side.max.x + 16.0, 16.0), max: vec2(screen.max.x - 16.0, screen.max.y - 16.0) };
        let preview_h = 150.0;
        let content = Rect { min: main.min, max: vec2(main.max.x, main.max.y - preview_h) };
        let mut cfg = self.cfg;
        let (mut tint, mut clarity, mut appearance, mut round, mut font, mut icon, mut accent) = (self.tint, self.clarity, self.appearance, self.round, self.font, self.icon, self.accent);
        let (mut search, mut fill, mut float) = (self.search, self.fill, self.float);
        // the apps to offer: the ones on the dock now, and the ones already chosen
        self.frame += 1;
        if self.frame % 90 == 1 {
            self.seen = st::dock_seen();
        }
        let mut offer = self.seen.clone();
        for a in &self.apps {
            if !offer.iter().any(|x| &x.0 == a) {
                offer.push((a.clone(), a.trim_end_matches(".exe").to_string()));
            }
        }
        let mut apps = self.apps.clone();
        let page = self.page;
        Panel::new("main", content).padding(18.0).show(ctx, |ui| {
            ScrollArea::new().show(ui, |ui| match page {
                0 => {
                    section(ui, t!("Материал", "Material"), |ui| {
                        ui.spacing = 4.0;
                        SettingsRow::new("Liquid Glass").icon(Icon::Drop, Color::TEAL).show(ui, |ui| {
                            ui.add(Toggle::new(&mut cfg.liquid));
                        });
                        ui.separator();
                        SettingsRow::new(t!("Тема", "Appearance")).icon(Icon::Moon, Color::PURPLE).show(ui, |ui| {
                            ui.add(Segmented::new(&mut appearance, &[t!("Светлая", "Light"), t!("Тёмная", "Dark"), t!("Авто", "Auto")]).width(250.0));
                        });
                        ui.separator();
                        SettingsRow::new(t!("Оттенок", "Tint")).icon(Icon::Layers, Color::INDIGO).show(ui, |ui| {
                            ui.add(Slider::new(&mut tint, 0.0..=1.0).width(200.0));
                        });
                        ui.separator();
                        SettingsRow::new(t!("Прозрачность", "Clarity")).icon(Icon::Eye, Color::BLUE).show(ui, |ui| {
                            ui.add(Slider::new(&mut clarity, 0.0..=1.0).width(200.0));
                        });
                        if cfg.liquid {
                            ui.separator();
                            SettingsRow::new(t!("Обновление", "Refresh")).icon(Icon::Layers, Color::GREEN).show(ui, |ui| {
                                const EVERY: [u8; 5] = [0, 1, 2, 5, 10];
                                let was = EVERY.iter().rposition(|&s| s <= cfg.look).unwrap_or(0);
                                let mut pick = was;
                                ui.add(Segmented::new(&mut pick, &[t!("Выкл", "Off"), t!("1 с", "1 s"), t!("2 с", "2 s"), t!("5 с", "5 s"), t!("10 с", "10 s")]).width(280.0));
                                if pick != was {
                                    cfg.look = EVERY[pick];
                                }
                            });
                            ui.caption(match cfg.look {
                                0 => t!("Стекло обновляет фон только когда окно появляется, исчезает или двигается под доком.", "The glass looks at what is behind it only when a window comes, goes or moves under the dock."),
                                1 => t!("Стекло обновляет фон каждую секунду, пока под доком есть окно, плавно переходя к новому кадру. Больше всего нагружает процессор.", "The glass looks at what is behind it every second while a window lies under the dock, and blends each look into the next: it never stands still. Uses the most processor time."),
                                _ => t!("Как часто стекло обновляет фон, пока под доком есть окно. Каждый новый кадр плавно проявляется за секунду.", "How often the glass looks at what is behind it while a window lies under the dock. Each new look is blended in over a second."),
                            });
                        }
                    });
                    section(ui, t!("Акцент", "Accent"), |ui| {
                        ui.horizontal(|ui| swatches(ui, &mut accent));
                    });
                    section(ui, t!("Шрифт", "Font"), |ui| {
                        ui.add(Segmented::new(&mut font, &["Inter", "Segoe UI Variable", "Segoe UI"]).fit());
                        ui.caption(t!("Inter: открытый шрифт, наиболее близкий к шрифту macOS.", "Inter is the open font closest to the Mac's own."));
                    });
                }
                1 => {
                    section(ui, t!("Док", "Dock"), |ui| {
                        ui.spacing = 4.0;
                        let mut height = st::nearest_size(&st::DOCK_HEIGHTS, cfg.dock as f32);
                        SettingsRow::new(t!("Размер дока", "Dock size")).icon(Icon::Window, Color::TEAL).show(ui, |ui| {
                            ui.add(Segmented::new(&mut height, &["XS", "S", "M", "L", "XL"]).width(230.0));
                        });
                        cfg.dock = st::DOCK_HEIGHTS[height.min(4)];
                        ui.separator();
                        SettingsRow::new(t!("Размер значков", "Icon size")).icon(Icon::Grid, Color::BLUE).show(ui, |ui| {
                            ui.add(Segmented::new(&mut icon, &["XS", "S", "M", "L", "XL"]).width(230.0));
                        });
                        ui.caption(t!("Часы и значки состояния подстраиваются под высоту дока. У значков остаётся отступ сверху и снизу, поэтому на небольшом доке они меньше.", "The clock and the status symbols follow the dock size. An icon keeps a little air above and below, so a small dock holds a smaller icon."));
                        ui.separator();
                        SettingsRow::new(t!("Скругление", "Roundness")).icon(Icon::Window, Color::PURPLE).show(ui, |ui| {
                            ui.add(Slider::new(&mut round, 0.0..=1.0).width(200.0));
                        });
                    });
                    section(ui, t!("Развёрнутые окна", "Maximized apps"), |ui| {
                        ui.spacing = 4.0;
                        ui.add(Segmented::new(&mut fill, &[t!("Над доком", "With the dock below"), t!("Во весь экран", "Full screen")]).fit());
                        ui.caption(if fill == 1 { t!("Развёрнутые окна занимают весь экран. Выбранные ниже приложения останавливаются над доком.", "Maximized apps take the whole screen. The apps switched on below keep the dock under them instead.") } else { t!("Развёрнутые окна останавливаются над доком. Выбранные ниже приложения занимают весь экран.", "Maximized apps stop above the dock. The apps switched on below take the whole screen instead.") });
                        ui.separator();
                        SettingsRow::new(t!("Док поверх полноэкранного окна", "Dock over a full-screen app")).icon(Icon::Eye, Color::TEAL).show(ui, |ui| {
                            ui.add(Segmented::new(&mut float, &[t!("Выступ", "Notch"), t!("Скрыт", "Hides"), t!("Поверх", "Stays")]).width(280.0));
                        });
                        ui.caption(match float {
                            0 => t!("Док сворачивается в компактный выступ у нижнего края с запущенными приложениями и часами. Наведите на него, чтобы поднять док.", "The dock folds into a small notch on the bottom edge with the running apps and the clock. It stands up when you point at it."),
                            1 => t!("Док полностью скрывается, пока курсор не коснётся нижнего края экрана.", "The dock hides completely until the pointer reaches the bottom edge of the screen."),
                            _ => t!("Док остаётся видимым поверх полноэкранных приложений.", "The dock stays visible over full-screen apps."),
                        });
                        for (exe, name) in &offer {
                            ui.separator();
                            let mut on = apps.contains(exe);
                            SettingsRow::new(name).icon(Icon::Window, if on { Color::BLUE } else { Color::gray(0.45) }).show(ui, |ui| {
                                ui.add(Toggle::new(&mut on));
                            });
                            if on != apps.contains(exe) {
                                if on { apps.push(exe.clone()) } else { apps.retain(|a| a != exe) }
                            }
                        }
                    });
                    section(ui, t!("На доке", "On the dock"), |ui| {
                        ui.spacing = 4.0;
                        SettingsRow::new(t!("Поиск", "Search")).icon(Icon::Search, Color::ORANGE).show(ui, |ui| {
                            ui.add(Segmented::new(&mut search, &[t!("Выкл", "Off"), t!("Значок", "Icon"), t!("Поле", "Pill")]).width(240.0));
                        });
                        ui.separator();
                        SettingsRow::new(t!("Представление задач и рабочие столы", "Task View and desktops")).icon(Icon::Layers, Color::INDIGO).show(ui, |ui| {
                            ui.add(Toggle::new(&mut cfg.taskview));
                        });
                        ui.separator();
                        SettingsRow::new(t!("Уведомления", "Notifications")).icon(Icon::Bell, Color::RED).show(ui, |ui| {
                            ui.add(Toggle::new(&mut cfg.bell));
                        });
                        ui.separator();
                        SettingsRow::new(t!("Индикаторы запущенных приложений", "Show running apps")).icon(Icon::Flash, Color::GREEN).show(ui, |ui| {
                            ui.add(Toggle::new(&mut cfg.dots));
                        });
                    });
                }
                _ => {
                    section(ui, t!("Пуск", "Start"), |ui| {
                        ui.spacing = 4.0;
                        SettingsRow::new(t!("Быстрый доступ", "Quick access")).icon(Icon::Star, Color::YELLOW).show(ui, |ui| {
                            ui.add(Toggle::new(&mut cfg.favorites));
                        });
                        if cfg.favorites {
                            SettingsRow::new(t!("Строки", "Rows")).show(ui, |ui| {
                                let mut rows = (cfg.rows as usize).clamp(1, 4) - 1;
                                ui.add(Segmented::new(&mut rows, &["1", "2", "3", "4"]).width(200.0));
                                cfg.rows = rows as u8 + 1;
                            });
                            SettingsRow::new(t!("Заполнять часто открываемыми приложениями", "Fill up with the apps you open most")).show(ui, |ui| {
                                ui.add(Toggle::new(&mut cfg.mostused));
                            });
                        }
                        ui.caption(if cfg.mostused {
                            t!("По шесть приложений в строке: закреплённые в Пуске, затем часто открываемые. Если закреплено больше, добавляется строка. Правый клик по плитке закрепляет или открепляет её.", "Six apps a row: the ones pinned to Start, then the ones you open most. More pins than the rows hold add a row. Right-click a tile to pin it or take it off.")
                        } else {
                            t!("По шесть приложений в строке: только закреплённые в Пуске. Если закреплено больше, добавляется строка. Правый клик по приложению в списке закрепляет его.", "Six apps a row: only the ones pinned to Start. More pins than the rows hold add a row. Right-click an app in the list to pin it.")
                        });
                    });
                    section(ui, t!("Список приложений", "App list"), |ui| {
                        ui.spacing = 4.0;
                        SettingsRow::new(t!("Недавние приложения сверху", "Recent apps first")).icon(Icon::Layers, Color::BLUE).show(ui, |ui| {
                            let mut pick = match cfg.recent { 0 => 0, 1..=4 => 1, 5..=6 => 2, _ => 3 };
                            ui.add(Segmented::new(&mut pick, &[t!("Выкл", "Off"), "4", "6", "8"]).width(200.0));
                            cfg.recent = [0, 4, 6, 8][pick];
                        });
                        ui.caption(if cfg.recent == 0 { t!("Список идёт по алфавиту.", "The list runs from A to Z.") } else { t!("Сначала идут недавно установленные приложения (пока вы их не откроете), затем последние открытые. Остальные по алфавиту.", "Apps you just installed lead the list until you open them, then the ones you used last. The rest follows from A to Z.") });
                        ui.separator();
                        SettingsRow::new(t!("Магазин модов", "Mod store")).icon(Icon::Download, Color::PURPLE).show(ui, |ui| {
                            ui.add(Toggle::new(&mut cfg.store));
                        });
                        ui.caption(t!("Строка магазина модов WinRust вверху меню Пуск. Требует поиск WinRust.", "A row for WinRust's mod store at the top of Start. It needs WinRust's search."));
                    });
                    section(ui, t!("Боковой список", "Side list"), |ui| {
                        ui.spacing = 4.0;
                        SettingsRow::new(t!("Папки и инструменты рядом со списком", "Places and tools beside the list")).icon(Icon::Folder, Color::TEAL).show(ui, |ui| {
                            let mut on = cfg.links != 0;
                            ui.add(Toggle::new(&mut on));
                            if on != (cfg.links != 0) {
                                cfg.links = if on { st::START_LINKS_DEFAULT } else { 0 };
                            }
                        });
                        if cfg.links != 0 {
                            let half = st::START_LINKS.len().div_ceil(2);
                            let mut links = cfg.links;
                            ui.grid(2, 16.0, |ui, col| {
                                for (i, link) in st::START_LINKS.iter().enumerate().filter(|(i, _)| (*i >= half) == (col == 1)) {
                                    let mut on = links & (1 << i) != 0;
                                    ui.checkbox(&mut on, t!(link.2, link.1));
                                    links = links & !(1 << i) | (on as u32) << i;
                                }
                            });
                            cfg.links = links;
                            ui.caption(t!("Показываются в этом порядке. В Пуске помещается десять пунктов. Во время ввода их заменяют результаты поиска.", "Shown in this order. Start has room for ten. Search results take their place while you type."));
                        }
                    });
                    section(ui, t!("Часы", "Clock"), |ui| {
                        ui.spacing = 4.0;
                        SettingsRow::new(t!("Показывать секунды", "Show seconds")).icon(Icon::Calendar, Color::RED).show(ui, |ui| {
                            ui.add(Toggle::new(&mut cfg.seconds));
                        });
                    });
                }
            });
        });
        self.cfg = cfg;
        (self.tint, self.clarity, self.appearance, self.round, self.font, self.icon, self.accent) = (tint, clarity, appearance, round, font, icon, accent);
        (self.search, self.fill, self.float) = (search, fill, float);
        if apps != self.apps {
            st::set_dock_apps(&apps);
            self.apps = apps;
        }

        let area = Rect { min: vec2(main.min.x, main.max.y - preview_h), max: main.max };
        self.preview(ctx, area);
    }
}

/// Draws the window into a PNG without opening it: for the screenshots, and to look at a page while working on it.
fn shot(file: &str, app: &mut Glass, (w, h): (f32, f32)) -> Result<(), String> {
    let scale = 2.0;
    let (pw, ph) = ((w * scale) as u32, (h * scale) as u32);
    let mut host = rust_glass::headless::Headless::new(pw, ph, scale)?;
    app.setup(&mut host.ctx);
    host.settle(app, 3.0);
    image::save_buffer(file, &host.pixels(), pw, ph, image::ExtendedColorType::Rgba8).map_err(|e| e.to_string())
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut app = Glass::load();
    // asked for, or nobody has been here yet: the bar opens the page after a first install, this covers its failing to
    app.welcome = args.iter().any(|a| a == "--welcome") || st::welcome_due();
    let size = if app.welcome { welcome::WINDOW } else { (820.0, 640.0) };
    if let Some(file) = args.iter().position(|a| a == "--shot").and_then(|i| args.get(i + 1)) {
        // --page <n> [--tall <height>]: that page of the settings, in a window tall enough to see all of it
        let arg = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)?.parse::<f32>().ok());
        app.page = arg("--page").map_or(0, |n| n as usize).min(2);
        return shot(file, &mut app, (size.0, arg("--tall").unwrap_or(size.1)));
    }
    if app.welcome {
        st::welcome_seen();
    }
    let options = Options { title: "Oxid".into(), size, min_size: (700.0, 540.0), title_bar_follows_theme: true, icon: logo().map(|(width, height, rgba)| rust_glass::WindowIcon { width, height, rgba }), ..Default::default() };
    run(options, app)
}
