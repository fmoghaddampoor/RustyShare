use rustyshare::tools::{
    compare_semver, reverse_image_search_url, ReverseSearchEngine,
};
use rustyshare::uploader::{
    build_authorize_url, run_loopback_oauth_listener, shorten_url_with_credentials,
    OAuthProvider, UrlShortenerProvider, UrlShortenerSettings,
};
use std::cmp::Ordering;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::thread;
use std::time::Duration;

#[test]
fn oauth_authorize_urls_and_loopback_callback() {
    let imgur = build_authorize_url(
        OAuthProvider::Imgur,
        "cid_imgur_42",
        "http://127.0.0.1:48271/callback",
        "state_xyz",
    );
    assert!(imgur.contains("api.imgur.com/oauth2/authorize"));
    assert!(imgur.contains("cid_imgur_42"));
    assert!(imgur.contains("response_type=code"));

    let dropbox = build_authorize_url(
        OAuthProvider::Dropbox,
        "cid_dbx",
        "http://127.0.0.1:48271/callback",
        "st",
    );
    assert!(dropbox.contains("dropbox.com/oauth2/authorize"));
    assert!(dropbox.contains("token_access_type=offline"));

    let onedrive = build_authorize_url(
        OAuthProvider::OneDrive,
        "cid_od",
        "http://127.0.0.1:48271/callback",
        "st",
    );
    assert!(onedrive.contains("login.microsoftonline.com"));

    let gdrive = build_authorize_url(
        OAuthProvider::GoogleDrive,
        "cid_gd",
        "http://127.0.0.1:48271/callback",
        "st",
    );
    assert!(gdrive.contains("accounts.google.com/o/oauth2/v2/auth"));

    // Spin up real loopback OAuth callback listener on a dedicated port.
    let port = 48391u16;
    let client_handle = thread::spawn(move || {
        thread::sleep(Duration::from_millis(80));
        if let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) {
            let _ = stream.write_all(
                b"GET /callback?code=AUTH_CODE_RUSTYSHARE_981&state=ok HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
            );
            let _ = stream.flush();
            let mut resp_buf = [0u8; 256];
            let _ = stream.read(&mut resp_buf);
        }
    });

    let cb = run_loopback_oauth_listener(port, 5).expect("loopback listener receives code");
    let _ = client_handle.join();
    assert_eq!(cb.code.as_deref(), Some("AUTH_CODE_RUSTYSHARE_981"));
}

#[test]
fn semver_updater_reverse_search_and_shortener_passthrough() {
    assert_eq!(compare_semver("0.2.1", "v0.3.0"), Ordering::Less);
    assert_eq!(compare_semver("0.3.0", "v0.3.0"), Ordering::Equal);
    assert_eq!(compare_semver("1.0.0", "0.9.9"), Ordering::Greater);
    assert_eq!(compare_semver("0.3.1-beta", "0.3.0"), Ordering::Greater);

    let img_url = "https://cdn.example.com/shots/frame_99.png";
    let lens = reverse_image_search_url(img_url, ReverseSearchEngine::GoogleLens);
    let tineye = reverse_image_search_url(img_url, ReverseSearchEngine::TinEye);
    let bing = reverse_image_search_url(img_url, ReverseSearchEngine::BingVisual);
    assert!(lens.starts_with("https://lens.google.com/uploadbyurl?url="));
    assert!(tineye.starts_with("https://tineye.com/search?url="));
    assert!(bing.starts_with("https://www.bing.com/images/search?"));
    assert!(lens.contains("frame_99.png"));

    let short_cfg = UrlShortenerSettings {
        provider: UrlShortenerProvider::None,
        ..UrlShortenerSettings::default()
    };
    let same = shorten_url_with_credentials(img_url, &short_cfg, "", "").expect("passthrough");
    assert_eq!(same, img_url);
}
