pub mod crypto;
pub mod http_client;
pub mod oauth;
pub mod extra_destinations;
pub mod providers;
pub mod queue;
pub mod sxcu;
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
