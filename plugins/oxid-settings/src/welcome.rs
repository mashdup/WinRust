//! The welcome page: the five choices that shape the dock most, a few things that are good to know, and the dock's
//! preview under them. The bar opens it once after a first install (`oxid-settings --welcome`); "Welcome page" in the
//! sidebar of the settings brings it back.
//!
//! Nothing is written until something is chosen: what the page shows first is what the dock already is, the defaults
//! of `st::GLASS_DEFAULT`.

use super::*;
use rust_glass::context::HostCommand;

/// The window the page opens in: room for every choice without scrolling.
pub(crate) const WINDOW: (f32, f32) = (880.0, 680.0);

/// The three sizes offered here, as places in `st::DOCK_HEIGHTS` and `st::DOCK_ICONS`: S, M and XL of the settings.
const SIZES: [usize; 3] = [1, 2, 4];

const TIPS: [(Icon, Color, &str); 5] = [
    (Icon::Gear, Color::INDIGO, "Right-click the dock and choose Oxid settings to come back to all of this."),
    (Icon::Camera, Color::BLUE, "Print Screen lets you pick an area. Click the notice that follows to mark the picture up."),
    (Icon::Layers, Color::PURPLE, "Point at an app on the dock to see its windows, then click the one you want."),
    (Icon::Window, Color::TEAL, "Click the bottom right corner of the screen to show the desktop."),
    (Icon::Info, Color::ORANGE, "Not for you? uninstall.cmd in the folder you downloaded puts WinRust's own bar back."),
];

/// Which of the three sizes a dock `dock` logical px high is nearest to.
pub(crate) fn size_of(dock: u8) -> usize {
    st::nearest_size(&SIZES.map(|i| st::DOCK_HEIGHTS[i]), dock as f32)
}

/// What a maximized window does, in the user's words.
fn maximized(fill: usize, float: usize) -> &'static str {
    match (fill, float) {
        (0, _) => "Windows you maximize stop above the dock, so it is always in view.",
        (_, 0) => "Windows you maximize take the whole screen. The dock folds into a small notch on the bottom edge: point at it and the dock stands up.",
        (_, 1) => "Windows you maximize take the whole screen. The dock hides until the pointer reaches the bottom edge.",
        _ => "Windows you maximize take the whole screen, and the dock stays on top of them.",
    }
}

impl Glass {
    pub(crate) fn welcome(&mut self, ctx: &mut Context) {
        let screen = ctx.screen;
        let preview_h = 112.0;
        let body = Rect { min: vec2(16.0, 16.0), max: vec2(screen.max.x - 16.0, screen.max.y - 16.0 - preview_h) };
        let split = (body.min.x + (body.width() - 16.0) * 0.62).round();
        let left = Rect { min: body.min, max: vec2(split, body.max.y) };
        let right = Rect { min: vec2(split + 16.0, body.min.y), max: body.max };

        let logo = self.logo_id;
        let (mut appearance, mut accent, mut search, mut fill) = (self.appearance, self.accent, self.search, self.fill);
        let float = self.float;
        let was = size_of(self.cfg.dock);
        let mut size = was;
        Panel::new("welcome", left).padding(18.0).show(ctx, |ui| {
            ScrollArea::new().show(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Some(id) = logo {
                        ui.image(id, vec2(46.0, 46.0), 0.0);
                        ui.space(4.0);
                    }
                    let w = ui.available_width();
                    ui.vertical(w, |ui| {
                        ui.spacing = 2.0;
                        ui.heading("Welcome to Oxid");
                        ui.secondary("Five choices set up your dock. It changes as you pick.");
                    });
                });
                ui.space(4.0);
                section(ui, "Look", |ui| {
                    ui.spacing = 4.0;
                    SettingsRow::new("Appearance").icon(Icon::Moon, Color::PURPLE).show(ui, |ui| {
                        ui.add(Segmented::new(&mut appearance, &["Light", "Dark", "Auto"]).width(240.0));
                    });
                    ui.caption("Auto follows the light or dark mode of Windows.");
                    ui.separator();
                    SettingsRow::new("Accent").icon(Icon::Palette, Color::PINK).show(ui, |ui| swatches(ui, &mut accent));
                });
                section(ui, "Dock", |ui| {
                    ui.spacing = 4.0;
                    SettingsRow::new("Size").icon(Icon::Grid, Color::BLUE).show(ui, |ui| {
                        ui.add(Segmented::new(&mut size, &["Small", "Medium", "Large"]).width(240.0));
                    });
                    ui.separator();
                    SettingsRow::new("Search").icon(Icon::Search, Color::ORANGE).show(ui, |ui| {
                        ui.add(Segmented::new(&mut search, &["Off", "Icon", "Pill"]).width(240.0));
                    });
                    ui.separator();
                    SettingsRow::new("Maximized windows").icon(Icon::Window, Color::TEAL).show(ui, |ui| {
                        ui.add(Segmented::new(&mut fill, &["Above the dock", "Whole screen"]).width(240.0));
                    });
                    ui.caption(maximized(fill, float));
                });
            });
        });

        let mut go = None; // Some(true): done, the window closes; Some(false): on to the settings
        Panel::new("welcome-tips", right).padding(18.0).show(ctx, |ui| {
            ui.subheading("Good to know");
            ui.space(6.0);
            let w = ui.available_width();
            for (icon, color, text) in TIPS {
                ui.horizontal(|ui| {
                    let r = ui.allocate(vec2(28.0, 28.0));
                    {
                        let mut p = ui.painter();
                        p.gradient(r, 8.0, color.lerp(Color::WHITE, 0.14), color, vec2(0.0, 1.0));
                        p.icon(r.center(), 17.0, icon, Color::WHITE);
                    }
                    ui.space(4.0);
                    ui.vertical(w - 44.0, |ui| {
                        ui.label(text);
                    });
                });
                ui.space(8.0);
            }
            let row = Rect { min: vec2(right.min.x + 18.0, right.max.y - 18.0 - 34.0), max: vec2(right.max.x - 18.0, right.max.y - 18.0) };
            let half = ((row.width() - 8.0) / 2.0).floor();
            ui.row_in_rect("go", row, |ui| {
                if ui.add(Button::new("More settings").width(half)).clicked() {
                    go = Some(false);
                }
                if ui.add(Button::new("Done").prominent().width(half)).clicked() {
                    go = Some(true);
                }
            });
        });

        (self.appearance, self.accent, self.search, self.fill) = (appearance, accent, search, fill);
        if size != was {
            self.icon = SIZES[size];
            self.cfg.dock = st::DOCK_HEIGHTS[SIZES[size]];
        }
        self.preview(ctx, Rect { min: vec2(screen.min.x, screen.max.y - preview_h), max: screen.max });

        match go {
            Some(true) => ctx.host_commands.push(HostCommand::Close),
            Some(false) => {
                self.welcome = false;
                ctx.request_relayout();
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_sizes_are_sizes_the_settings_offer() {
        // each one a dock the settings also have, with an icon that fits it (7 px of the height stay free)
        for i in SIZES {
            let (icon, dock) = st::dock_sizes(st::DOCK_ICONS[i], st::DOCK_HEIGHTS[i], 0.0);
            assert_eq!((icon, dock), (st::DOCK_ICONS[i] as f32, st::DOCK_HEIGHTS[i] as f32));
        }
        // every size offered is found again
        assert_eq!(size_of(47), 2);
        assert_eq!(SIZES.map(|i| size_of(st::DOCK_HEIGHTS[i])), [0, 1, 2]);
        assert_eq!((size_of(34), size_of(44)), (0, 1)); // XS and L of the settings: the nearest of the three
    }

    #[test]
    fn a_first_install_is_greeted_once() {
        assert!(st::welcome_due_of(false, false)); // nothing shown, nothing chosen
        assert!(!st::welcome_due_of(true, false)); // shown
        assert!(!st::welcome_due_of(false, true)); // settings from before the page existed: an update, not a first install
    }

    #[test]
    fn maximized_windows_are_said_as_they_behave() {
        assert!(maximized(0, 0).contains("above the dock"));
        assert!(maximized(1, 0).contains("notch") && maximized(1, 1).contains("hides") && maximized(1, 2).contains("stays on top"));
    }
}
