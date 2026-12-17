//! The order of the two steps that give a RichEdit its look.
//!
//! `WM_SETFONT` resets a RichEdit's default character format, the text colour included (Chromium's
//! `NativeTextfieldWin::UpdateFont` re-applies the colour after setting the font for the same reason).
//! A colour applied before the font is therefore lost: it has to come after it. Keeping the order in
//! one place makes it testable and keeps the callers from drifting apart.

/// Runs the two steps that style an edit: the font first, then the colour that the font reset.
pub fn apply(font: impl FnOnce(), colour: impl FnOnce()) {
    font();
    colour();
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    /// The part of RichEdit this rule is about: a font change drops the text colour.
    struct Edit {
        colour: Cell<Option<u32>>,
    }

    impl Edit {
        fn set_font(&self) {
            self.colour.set(None); // WM_SETFONT: the default character format is replaced
        }

        fn set_colour(&self, colour: u32) {
            self.colour.set(Some(colour));
        }
    }

    #[test]
    fn the_text_colour_survives_the_font() {
        let edit = Edit { colour: Cell::new(None) };
        super::apply(|| edit.set_font(), || edit.set_colour(0x00FF_FFFF));
        assert_eq!(edit.colour.get(), Some(0x00FF_FFFF), "the font change dropped the colour applied before it");
    }
}
