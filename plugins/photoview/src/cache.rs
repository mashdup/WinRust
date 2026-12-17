//! The picture scaled down to the size it is shown at, kept only while it is still the same picture at that size.
//! A new picture of the same size (a folder of 1024x1024 shots) must not be drawn from the previous one's pixels (#510).

#[derive(Default)]
pub struct Scaled {
    key: Option<(u32, i32, i32)>, // picture generation, width, height
    px: Vec<u8>,
}

impl Scaled {
    /// The pixels for picture `shot` shown at `w` x `h`, if that is exactly what was made last.
    pub fn get(&self, shot: u32, w: i32, h: i32) -> Option<&[u8]> {
        (self.key == Some((shot, w, h))).then_some(self.px.as_slice())
    }

    pub fn set(&mut self, shot: u32, w: i32, h: i32, px: Vec<u8>) {
        (self.key, self.px) = (Some((shot, w, h)), px);
    }

    pub fn clear(&mut self) {
        (self.key, self.px) = (None, Vec::new());
    }
}

#[cfg(test)]
mod tests {
    use super::Scaled;

    #[test]
    fn the_next_picture_is_not_drawn_from_the_cache_at_the_same_size() {
        let mut s = Scaled::default();
        s.set(1, 1024, 1024, vec![1, 2, 3, 4]);
        assert_eq!(s.get(1, 1024, 1024), Some(&[1, 2, 3, 4][..]));
        // the next picture of the folder has the same size: it must be scaled, not shown as the old pixels (#510)
        assert_eq!(s.get(2, 1024, 1024), None);
    }

    #[test]
    fn a_zoom_or_resize_scales_again() {
        let mut s = Scaled::default();
        s.set(7, 800, 600, vec![9; 4]);
        assert_eq!(s.get(7, 800, 600).map(<[u8]>::len), Some(4));
        assert_eq!(s.get(7, 640, 480), None);
    }

    #[test]
    fn clearing_forgets_the_picture() {
        let mut s = Scaled::default();
        s.set(3, 10, 10, vec![5; 100]);
        s.clear();
        assert_eq!(s.get(3, 10, 10), None);
    }
}
