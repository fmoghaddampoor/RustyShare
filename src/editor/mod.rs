pub mod model;
pub mod rasterizer;

pub use model::{Annotation, AnnotationStyle, AnnotationTool, EditorDocument};
pub use rasterizer::{annotate_image_file, apply_box_blur, apply_pixelate, rasterize_annotations};