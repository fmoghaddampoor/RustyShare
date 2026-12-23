//! Conversion helpers between `image::RgbaImage` and BGRA `gpui::RenderImage` textures.

use gpui::RenderImage;
use image::{Frame, RgbaImage};
use smallvec::SmallVec;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// Number of decoded history thumbnails kept in memory unless a page shows more.
pub const MAX_CACHED_THUMBNAILS: usize = 96;

/// Converts an `image::RgbaImage` into a BGRA `gpui::RenderImage` ready for `gpui::img(...)` or `window.paint_image(...)`.
pub fn rgba_to_render_image(img: &RgbaImage) -> Arc<RenderImage> {
    let mut bgra = img.clone();
    for pixel in bgra.as_mut().chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Arc::new(RenderImage::new(SmallVec::from_elem(Frame::new(bgra), 1)))
}

/// Converts an owned `image::RgbaImage` into a BGRA `gpui::RenderImage` in place without cloning.
pub fn into_render_image(mut img: RgbaImage) -> Arc<RenderImage> {
    for pixel in img.as_mut().chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Arc::new(RenderImage::new(SmallVec::from_elem(Frame::new(img), 1)))
}

/// Bounded LRU cache mapping entry identifiers to decoded `gpui::RenderImage` thumbnails.
pub struct ThumbnailCache {
    capacity: usize,
    entries: HashMap<String, Arc<RenderImage>>,
    lru_order: VecDeque<String>,
}

impl Default for ThumbnailCache {
    fn default() -> Self {
        Self {
            capacity: MAX_CACHED_THUMBNAILS,
            entries: HashMap::new(),
            lru_order: VecDeque::new(),
        }
    }
}

impl ThumbnailCache {
    /// Raises the capacity so at least `count` thumbnails stay cached.
    pub fn ensure_capacity(&mut self, count: usize) {
        self.capacity = self.capacity.max(count);
    }

    /// Creates an empty thumbnail cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the number of cached thumbnails.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when no thumbnails are cached.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Retrieves a cached thumbnail and bumps it to most-recently-used.
    pub fn get(&mut self, key: &str) -> Option<Arc<RenderImage>> {
        let image = self.entries.get(key).cloned()?;
        self.touch_key(key);
        Some(image)
    }

    /// Inserts or replaces a thumbnail and evicts oldest entries past the capacity.
    pub fn insert(&mut self, key: impl Into<String>, image: Arc<RenderImage>) {
        let key = key.into();
        self.entries.insert(key.clone(), image);
        self.touch_key(&key);
        while self.entries.len() > self.capacity {
            if let Some(oldest) = self.lru_order.pop_front() {
                self.entries.remove(&oldest);
            } else {
                break;
            }
        }
    }

    /// Removes a specific entry from the cache if present.
    pub fn remove(&mut self, key: &str) -> Option<Arc<RenderImage>> {
        self.lru_order.retain(|existing| existing != key);
        self.entries.remove(key)
    }

    /// Clears all cached thumbnails.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.lru_order.clear();
    }

    fn touch_key(&mut self, key: &str) {
        if let Some(pos) = self.lru_order.iter().position(|existing| existing == key) {
            self.lru_order.remove(pos);
        }
        self.lru_order.push_back(key.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn rgba_to_render_image_swaps_red_and_blue_to_bgra() {
        let rgba = RgbaImage::from_pixel(2, 2, Rgba([10, 40, 210, 255]));
        let render_img = rgba_to_render_image(&rgba);
        let bytes = render_img.as_bytes(0).expect("frame 0 bytes");
        assert_eq!(&bytes[0..4], &[210, 40, 10, 255]);
    }

    #[test]
    fn thumbnail_cache_evicts_oldest_beyond_cap() {
        let sample = RgbaImage::from_pixel(1, 1, Rgba([255, 255, 255, 255]));
        let image = rgba_to_render_image(&sample);
        let mut cache = ThumbnailCache::new();
        for idx in 0..(MAX_CACHED_THUMBNAILS + 5) {
            cache.insert(format!("item_{idx}"), Arc::clone(&image));
        }
        assert_eq!(cache.len(), MAX_CACHED_THUMBNAILS);
        assert!(cache.get("item_0").is_none());
        assert!(cache.get("item_4").is_none());
        assert!(cache.get("item_5").is_some());
    }

    #[test]
    fn a_raised_capacity_keeps_every_shown_thumbnail() {
        let image = rgba_to_render_image(&RgbaImage::from_pixel(1, 1, Rgba([255, 255, 255, 255])));
        let shown_count = MAX_CACHED_THUMBNAILS + 40;
        let mut cache = ThumbnailCache::new();
        cache.ensure_capacity(shown_count);
        for item_number in 0..shown_count {
            cache.insert(format!("item_{item_number}"), Arc::clone(&image));
        }
        assert_eq!(cache.len(), shown_count);
        assert!(cache.get("item_0").is_some());
    }
}