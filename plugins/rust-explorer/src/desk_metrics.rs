//! Desktop icon metrics: the icon size, the grid cell and the label font, in DIP.
//!
//! Kept apart from the shell code so the numbers can be reasoned about (and tested) without Windows.

/// (icon, cell width, cell height) in DIP for the desktop size preset `scale` (percent).
///
/// Modelled on the Windows 11 presets: the default is Medium (48 DIP), not the 32 DIP Small, and
/// the cell only grows with the icon plus the label it has to fit, not linearly with the preset.
pub(crate) fn desktop_metrics(scale: u32) -> (i32, i32, i32) {
    match scale {
        75 => (32, 76, 78),   // Small
        85 => (40, 76, 88),   // Compact-Medium (kept for the old preset)
        125 => (64, 92, 114), // Large
        _ => (48, 78, 98),    // 100: Medium, the Windows 11 default
    }
}

/// Label font size in px from the system icon font height `base_h`.
///
/// `scale` is accepted for the callers, but deliberately ignored: Windows keeps the icon title
/// font (`SPI_GETICONTITLELOGFONT`) whatever the icon preset, so a bigger icon does not mean a
/// bigger label.
pub(crate) fn label_font_px(base_h: i32, scale: u32) -> f32 {
    let _ = scale;
    (base_h as f32 * 0.90).clamp(10.5, 22.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_11_sizes() {
        // Medium, the Windows 11 default: 48 DIP icons in a 78x98 cell
        assert_eq!(desktop_metrics(100), (48, 78, 98));
        // Small, Compact-Medium, Large
        assert_eq!(desktop_metrics(75), (32, 76, 78));
        assert_eq!(desktop_metrics(85), (40, 76, 88));
        assert_eq!(desktop_metrics(125), (64, 92, 114));
        // an unknown value falls back to the default instead of a tiny icon
        assert_eq!(desktop_metrics(37), (48, 78, 98));
    }

    #[test]
    fn cell_grows_with_the_icon_not_faster() {
        // the cell follows the icon: at 125% the icon is half again as wide, the gap must not double
        let (i100, cx100, cy100) = desktop_metrics(100);
        let (i125, cx125, cy125) = desktop_metrics(125);
        assert!(i125 > i100);
        assert!(
            cx125 - i125 <= cx100 - i100,
            "cell padding grew with the icon size"
        );
        assert!(
            cy125 - i125 <= cy100 - i100,
            "cell padding grew with the icon size"
        );
    }

    #[test]
    fn label_font_does_not_grow_with_the_icon_size() {
        // the label keeps the system icon font size: only the icons get bigger
        assert_eq!(label_font_px(12, 100), label_font_px(12, 125));
        assert_eq!(label_font_px(12, 75), label_font_px(12, 100));
    }
}
