#[path = "../src/fit.rs"]
mod fit;

// Keep the sizing arithmetic validated even on hosts where the Windows-only crate cannot be linked.
const _: () = {
    assert!(fit::keep_natural_widths(true, false));
    assert!(fit::keep_natural_widths(false, true));
    assert!(!fit::keep_natural_widths(false, false));
    assert!(fit::content_width(3, 2, 4, 44, 160, 56, 198) == 56 + 3 * 44 + 2 * 160 + 4 * 4 + 198);
    assert!(fit::content_width(0, 0, 4, 44, 160, 0, 128) == 128);
    assert!(fit::content_width(0, 0, 4, 44, 160, 56, 128) == 184);
    assert!(fit::compact_width(36, 8) == 52);
    assert!(fit::compact_width(0, 8) == 16);
    assert!(fit::compact_width(24, -3) == 24);
    assert!(fit::dock_width(1920, 1152, Some(900), 720, 240) == 900);
    assert!(fit::dock_width(1920, 1152, Some(100), 720, 240) == 240);
    assert!(fit::dock_width(1920, 1152, None, 720, 240) == 1152);
    assert!(fit::centered_x(1920, 800) == 560);
    assert!(fit::fitted_width(220, 100, 240) == 220);
    assert!(fit::dock_cell(5, 400, 52, 16) == 52);
    assert!(fit::dock_cell(10, 400, 52, 16) == 40);
    assert!(fit::dock_cell(40, 400, 52, 16) == 16);
};

#[test]
fn floating_layout_keeps_natural_button_widths_without_changing_other_modes() {
    assert!(fit::keep_natural_widths(true, false));
    assert!(fit::keep_natural_widths(false, true));
    assert!(!fit::keep_natural_widths(false, false));
}

#[test]
fn content_width_includes_both_end_clearances_and_natural_buttons() {
    assert_eq!(fit::content_width(3, 2, 4, 44, 160, 56, 198), 56 + 3 * 44 + 2 * 160 + 4 * 4 + 198);
}

#[test]
fn content_width_handles_empty_rows_and_only_the_right_group() {
    assert_eq!(fit::content_width(0, 0, 4, 44, 160, 0, 128), 128);
    assert_eq!(fit::content_width(4, 0, 4, 44, 160, 50, 128), 50 + 4 * 44 + 3 * 4 + 128);
    assert_eq!(fit::content_width(0, 0, 4, 44, 160, 56, 128), 184);
}

#[test]
fn dock_width_fits_contents_or_preserves_the_default() {
    assert_eq!(fit::dock_width(1920, 1152, Some(900), 720, 240), 900);
    assert_eq!(fit::dock_width(1920, 1152, Some(100), 720, 240), 240);
    assert_eq!(fit::dock_width(1920, 1152, None, 720, 240), 1152);
}

#[test]
fn compact_buttons_reserve_the_pitch_the_bar_draws() {
    // icon size 150% on a normal bar: `layout()` draws 36 + 2 * 8 = 52 px per icon-only button, so the fit has to
    // reserve 52, not the 44 px bar-size slot (a short fit left the last buttons under the tray and the widgets)
    let compact = fit::compact_width(36, 8);
    assert_eq!(compact, 52);
    let left = 6 + compact + 4 + 42;
    assert_eq!(fit::content_width(3, 0, 4, compact, 160, left, 300), left + 3 * 52 + 2 * 4 + 300);
    assert!(fit::content_width(3, 0, 4, 44, 160, left, 300) < fit::content_width(3, 0, 4, compact, 160, left, 300));
}

#[test]
fn content_fit_is_centered_on_the_screen() {
    assert_eq!(fit::centered_x(1920, 800), 560);
    assert_eq!(fit::centered_x(1365, 901), 232);
}

#[test]
fn fitted_width_stays_on_screen_and_respects_a_minimum_when_possible() {
    assert_eq!(fit::fitted_width(1920, 600, 240), 600);
    assert_eq!(fit::fitted_width(1920, 100, 240), 240);
    assert_eq!(fit::fitted_width(1920, 2400, 240), 1920);
    assert_eq!(fit::fitted_width(220, 100, 240), 220);
}

#[test]
fn dock_cell_shrinks_when_apps_exceed_available_room() {
    assert_eq!(fit::dock_cell(0, 400, 52, 16), 52);
    assert_eq!(fit::dock_cell(5, 400, 52, 16), 52);
    assert_eq!(fit::dock_cell(10, 400, 52, 16), 40);
    assert_eq!(fit::dock_cell(20, 400, 52, 16), 20);
    assert_eq!(fit::dock_cell(40, 400, 52, 16), 16);
    assert_eq!(fit::dock_cell(5, 0, 52, 16), 16);
}
