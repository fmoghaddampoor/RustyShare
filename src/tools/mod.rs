/// Image processing, composition, and effect stacks.
pub mod image_utils;
/// QR code generation and recognition.
pub mod qr;
/// GitHub release discovery and MSI installation.
pub mod updater;
pub(crate) mod ffmpeg_setup;
pub(crate) mod sharex_preset;
/// File hashing, folder indexing, network, and desktop utilities.
pub mod utilities;

pub use image_utils::{
    apply_effect_layer, apply_effect_preset, apply_effect_stack, auto_crop_image, combine_images,
    create_thumbnail_image, split_image_grid, CombineDirection, ImageEffectLayer,
    ImageEffectPreset, NamedEffectPreset, WatermarkCorner,
};
pub use qr::{decode_qr_from_image, generate_qr_image};
pub use updater::{
    check_github_latest_release, compare_semver, download_release_asset,
    reverse_image_search_url, ReverseSearchEngine, UpdateCheckInfo,
};
pub use utilities::{
    apply_dns_preset, batch_convert_images, compute_file_hashes, crc32_hex, delete_ftp_file,
    download_ftp_file, format_color_variants, generate_directory_index, hsl_to_rgb,
    list_ftp_directory, list_network_adapters, md5_hex, render_code_snippet_image, rgb_to_cmyk,
    rgb_to_hsl, rgb_to_hsv, sha1_hex, sha512_hex, ColorVariants, DnsPreset, FileHashReport,
    FtpRemoteEntry, IndexFormat, rename_ftp_entry,
};
pub(crate) mod media_extras;
