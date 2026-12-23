/// Editable annotations, selections, and transformations.
pub mod model;
/// Drawing text and annotations into raster images.
pub mod rasterizer;

pub use model::{
    format_step_value, Annotation, AnnotationStyle, AnnotationTool, CutoutStyle, EditorDocument,
    FontFamilyChoice, StepStyle, StickerKind,
};
pub use rasterizer::{
    annotate_image_file, apply_box_blur, apply_pixelate, blur_region_patch, draw_text_onto_rgba,
    magnify_circle_patch, pixelate_region_patch, rasterize_annotations, render_annotation_patch,
};
pub(crate) mod fonts;
