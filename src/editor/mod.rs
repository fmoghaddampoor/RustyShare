pub mod model;
pub mod rasterizer;

pub use model::{Annotation, AnnotationStyle, AnnotationTool, EditorDocument};
pub use rasterizer::{
    annotate_image_file, apply_box_blur, apply_pixelate, blur_region_patch,
    magnify_circle_patch, pixelate_region_patch, rasterize_annotations,
};