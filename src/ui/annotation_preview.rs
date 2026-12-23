//! Incremental annotation preview shared by the capture overlay and the Image Editor page.
//!
//! Flattening and uploading a whole desktop for every pointer move is too slow, so the
//! annotations that stay put are flattened once and the annotation being drawn or moved is
//! rendered as a small patch on top.

use crate::editor::{render_annotation_patch, rasterize_annotations, Annotation};
use crate::ui::gpui_image::{into_render_image, rgba_to_render_image};
use gpui::{point, px, size, Bounds, Corners, Pixels, RenderImage, Window};
use image::RgbaImage;
use std::sync::Arc;

/// Rendered patch of one annotation, positioned in image pixels.
#[derive(Clone)]
pub struct AnnotationPatch {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    render: Arc<RenderImage>,
}

impl AnnotationPatch {
    /// Paints the patch over an image displayed in `image_bounds`.
    pub fn paint(&self, window: &mut Window, image_bounds: Bounds<Pixels>, image_size: (f32, f32)) {
        let horizontal_scale = image_bounds.size.width.as_f32() / image_size.0.max(1.0);
        let vertical_scale = image_bounds.size.height.as_f32() / image_size.1.max(1.0);
        let patch_bounds = Bounds::new(
            point(
                image_bounds.left() + px(self.left * horizontal_scale),
                image_bounds.top() + px(self.top * vertical_scale),
            ),
            size(
                px(self.width * horizontal_scale),
                px(self.height * vertical_scale),
            ),
        );
        let _ = window.paint_image(
            patch_bounds,
            patch_bounds,
            Corners::default(),
            Arc::clone(&self.render),
            0,
            false,
        );
    }
}

struct SettledLayer {
    annotations: Vec<Annotation>,
    image: RgbaImage,
    render: Arc<RenderImage>,
}

/// Caches the flattened settled annotations and the patch of the one that is changing.
#[derive(Default)]
pub struct AnnotationPreview {
    settled: Option<SettledLayer>,
    base_render: Option<Arc<RenderImage>>,
    live: Option<(Annotation, AnnotationPatch)>,
}

impl AnnotationPreview {
    /// Brings both layers up to date, redoing only the work whose annotations changed.
    pub fn update(
        &mut self,
        base: &RgbaImage,
        settled: Vec<Annotation>,
        live: Option<Annotation>,
    ) {
        let settled_unchanged = match &self.settled {
            Some(layer) => layer.annotations == settled,
            None => settled.is_empty(),
        };
        if !settled_unchanged {
            self.live = None;
            self.settled = if settled.is_empty() {
                None
            } else {
                let image = match self.settled.take() {
                    // A finished annotation is appended, so only that one needs drawing.
                    Some(layer) if settled.starts_with(&layer.annotations) => {
                        rasterize_annotations(&layer.image, &settled[layer.annotations.len()..])
                    }
                    _ => rasterize_annotations(base, &settled),
                };
                let render = rgba_to_render_image(&image);
                Some(SettledLayer { annotations: settled, image, render })
            };
        }

        let Some(live) = live else {
            self.live = None;
            return;
        };
        if self.live.as_ref().is_some_and(|(drawn, _)| *drawn == live) {
            return;
        }
        let background = self.settled.as_ref().map_or(base, |layer| &layer.image);
        self.live = render_annotation_patch(background, &live).map(|(left, top, image)| {
            let patch = AnnotationPatch {
                left: left as f32,
                top: top as f32,
                width: image.width() as f32,
                height: image.height() as f32,
                render: into_render_image(image),
            };
            (live, patch)
        });
    }

    /// Flattened settled annotations, or `None` while the untouched base image can be shown.
    pub fn settled_render(&self) -> Option<Arc<RenderImage>> {
        self.settled.as_ref().map(|layer| Arc::clone(&layer.render))
    }

    /// Everything below the live patch, falling back to `base` when nothing else is drawn.
    pub fn background_render(&mut self, base: &RgbaImage) -> Arc<RenderImage> {
        self.settled_render().unwrap_or_else(|| {
            Arc::clone(self.base_render.get_or_insert_with(|| rgba_to_render_image(base)))
        })
    }

    /// Patch of the annotation that is being drawn or moved.
    pub fn live_patch(&self) -> Option<AnnotationPatch> {
        self.live.as_ref().map(|(_, patch)| patch.clone())
    }
}
