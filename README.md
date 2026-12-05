# RustyShare

RustyShare is a Windows desktop app for screenshot capture, annotation, recording, OCR, and file sharing. It runs from the dashboard and the system tray. Global hotkeys can run capture and recording workflows without opening the dashboard.

## Using the app

- **Capture** opens fullscreen, window, monitor, region, and scrolling modes. Region capture can annotate before saving. Capture settings control what happens afterward, including saving, copying, opening the editor, and uploading.
- **History** stores captures and recordings. Open a GIF, choose **Trim GIF**, then choose the inclusive first and last frames. The trimmed GIF appears in History as a new file.
- **Hotkeys → Custom Workflows** lets you bind video or GIF recording to the active window, the last selected region, or a custom rectangle. Custom-region capture and recording use virtual desktop coordinates, which can be negative on secondary monitors.
- **Tools → Background Remover** lets you open an image, click a background color, and adjust tolerance before saving a transparent PNG. It removes connected pixels similar to the sampled color.
- **Tools → Photo Editor** opens, stacks, positions, and adjusts image layers. Import a same-size grayscale mask for a layer, save an editable `.rsphoto` project, or export a flattened PNG.
- **Settings → Uploaders & Watch** configures independent image, text, and file destinations, URL shortening, and watch folders. **Confirm before uploading** shows the file and destination. **Show upload result** opens the resulting link with copy and open actions.
- **Google Cloud Storage** accepts an OAuth sign-in or a Storage access token. The bucket's permissions determine access to the returned object URL. **Immich** takes a server URL and an API key and can create public links when enabled.

## Build and inspect the code

Build from the repository root on Windows with the Rust MSVC toolchain and Windows SDK.

```powershell
cargo build --locked --bins
cargo test --locked --all-targets
cargo doc --locked --no-deps
```

The app entry point is [src/main.rs](src/main.rs). [src/lib.rs](src/lib.rs) describes the subsystem modules, and [src/app.rs](src/app.rs) connects the dashboard, tray, capture, upload, and background jobs. `rustyshare-mcp.exe` runs the MCP server over standard input and output. It talks to the desktop app over the local IPC transport for commands that need the running app.

Use `cargo rustdoc --lib --locked -- -W missing_docs` to locate public API items that still need documentation.

## Publish an installer

The Rust publisher builds and stages the application, browser integration, and desktop and Start menu shortcuts in one Windows Installer package. It uses WiX, installs the package silently, verifies the replacement app is running, and commits and pushes the release.

```powershell
cargo run --manifest-path tools/publisher/Cargo.toml -- --bump patch
```

The default output is `publish/<major>.<minor>.<patch>/RustyShare-<version>-x64.msi`. The publisher retains the five newest releases. Publishing requires Git write access to the configured remote.
