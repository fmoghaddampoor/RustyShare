/// Encoding, hashing, and request signing for upload services.
pub mod crypto;
/// WinHTTP requests, multipart encoding, and transfer progress.
pub mod http_client;
mod mediafire;
/// Browser authorization, loopback callbacks, and token refresh.
pub mod oauth;
pub(crate) mod privatebin;
/// Service-specific integrations for additional upload destinations.
pub mod extra_destinations;
/// Upload provider configuration, routing, and protocol handlers.
pub mod providers;
/// Upload job state, progress, cancellation, and retry metadata.
pub mod queue;
pub(crate) mod s3;
pub(crate) mod sftp;
/// ShareX custom uploader profiles and response templates.
pub mod sxcu;
/// Stable file detection and processing rules for watched folders.
pub mod watch_folder;

pub use oauth::{
    build_authorize_url, exchange_oauth_code, run_loopback_oauth_listener, OAuthCallbackResult,
    OAuthProvider,
};
pub use providers::{
    delete_remote_url, download_url_to_file, extract_json_path, format_uploaded_url,
    resolve_provider_for_kind, run_external_cli_action, shorten_url, shorten_url_with_credentials,
    upload_file_for_kind, upload_file_with_settings, CustomHttpBodyMode, FtpProtocol,
    UploadContentKind, UploadOutcome, UploaderProvider, UploaderSettings, UrlShortenerProvider,
    UrlShortenerSettings,
};
pub use queue::{UploadQueueManager, UploadTaskEntry, UploadTaskStatus};
pub use sxcu::{evaluate_sxcu_expression, parse_sxcu_json, serialize_sxcu_json, SxcuUploader};
pub use watch_folder::{matches_glob_patterns, WatchFolderHit, WatchFolderRule, WatchFolderTracker};
mod additional_providers;
