# RustyShare

RustyShare is a Windows desktop app for screenshot capture, annotation, recording, OCR, and file sharing. It runs from the dashboard and the system tray. Global hotkeys can run capture and recording workflows without opening the dashboard.

## Using the app

- **Capture** opens fullscreen, window, monitor, region, and scrolling modes. Region capture can annotate before saving. Capture settings control what happens afterward, including saving, copying, opening the editor, and uploading.
- **History** stores captures and recordings. Open a GIF, choose **Trim GIF**, then choose the inclusive first and last frames. The trimmed GIF appears in History as a new file.
- **Hotkeys → Custom Workflows** lets you bind video or GIF recording to the active window, the last selected region, or a custom rectangle. Custom-region capture and recording use virtual desktop coordinates, which can be negative on secondary monitors.
- **Tools → Background Remover** isolates the subject using the bundled U2NETP model and ONNX Runtime. Open an image, choose **Isolate subject**, then save a transparent PNG. Click a background color to use connected-color removal, or select another compatible ONNX segmentation model.
- **Tools → Photo Editor** supports rectangle, ellipse, lasso, and magic wand selections for retouching. Layers can share group visibility, use a grayscale mask or layer styles, and be adjusted with editable brightness, contrast, and saturation layers. Save an editable `.rsphoto` project or export a flattened PNG.
- **Tools → Media Utilities** compares two images side by side or with a wipe, exports ICO files, adds gradient backgrounds and rounded corners, and creates GIFs from ordered still images. It can inspect image metadata and save a stripped copy. Install FFmpeg and FFprobe for media container metadata. Optional image analysis sends a resized image to the configured HTTPS vision provider when you choose **Analyze**.
- **Tools → Mouse Highlighter** draws a click-through ring around the live pointer and changes its color while a mouse button is held.
- **Tools → Remote Storage** browses FTP, FTPS, SFTP, and S3/R2 using the connection from **Uploaders & Watch**. Search and sort listings, rename files and folders, or download files. In S3/R2, **Load Entire Folder** includes all pages in search and sorting, and folder renames copy objects before removing the old keys.
- **SFTP** uses the configured username and password. Verify the server's RSA host key with its administrator and add it to your Windows OpenSSH `known_hosts` file before connecting.
- **Settings → Uploaders & Watch** configures independent image, text, and file destinations, URL shortening, and watch folders. **Confirm before uploading** shows the file and destination. **Show upload result** opens the resulting link with copy and open actions.
- **Google Cloud Storage** accepts an OAuth sign-in or a Storage access token. The bucket's permissions determine access to the returned object URL. **Immich** takes a server URL and an API key and can create public links when enabled.
- **PrivateBin** encrypts text locally and can add a paste password, expiration, or burn-after-reading setting. Use an ASCII paste password with older PrivateBin versions. **MediaFire** requires an account, developer application ID, and API key.
- **Seafile** uploads to a library and creates a download link. **Streamable** accepts video files. **Plik** supports an optional upload token, expiration, and one-time downloads.
- **Upload Folder** creates a ZIP and queues it through the configured file destination.
- **After Capture** can copy the saved screenshot as an Explorer file, or open it as a new layer in the Photo Editor. It can also pin the screenshot, scan it for QR codes, reveal the saved file in Explorer, or copy its folder path. Custom workflows can stop uploads, shorten clipboard links, and open History, the Photo Editor, or Background Remover.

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

Check out [RustyMsi](https://github.com/fmoghaddampoor/RustyMsi) next to this repository
(`C:\Development\RustyMsi` when RustyShare is in `C:\Development\RustyShare`).
The publisher uses the sibling Rust crate to author the MSI.

The following command builds and installs the current checkout.

```powershell
cargo run --locked --manifest-path tools/publisher/Cargo.toml -- --local
```

The local MSI uses the current version and is saved under `target/local-installer/`. The command verifies the installed binaries and checks that RustyShare is running.
Interactive and silent installer sessions each leave a timestamped log in
`%LOCALAPPDATA%\RustyShare\Installer\Logs`.

Open the MSI to see the branded Welcome page. Select Next, then use Browse or
edit the install folder before installing or upgrading. Setup reports the
Windows Installer progress and shows the result on the Finish page. Leave
**Launch RustyShare** checked to open the app when you select **Finish**. To move
an installation using the very same MSI, uninstall it before running Setup again.

The Rust publisher uses RustyMsi to package both RustyShare executables, browser integration,
subject-removal runtime and model, and their notices in one per-user x64 MSI. It verifies
the size of the MS-ZIP and LZX cabinets and keeps the smaller one. It verifies
SHA-256 checksums for downloaded assets, installs the package silently, verifies the replacement
app is running, and commits and pushes versioned releases. The MSI keeps RustyShare's existing
upgrade identity and remembers the install folder and shortcut preferences.

Use `msiexec /i "RustyShare-x64.msi" /qn /norestart` for unattended installation. Silent setup closes any running installed RustyShare or MCP process and opens RustyShare when installation succeeds. In interactive setup, you can give setup permission to close the processes, close them yourself and retry, or cancel.

RustyShare draws its own branding and toolbar icons and generates its capture sounds. The app and editor use redistributable open fonts, and the installer includes their notices. Saved annotations that referenced a Windows font use a bundled font when reopened. Native operating-system controls use the platform's default style. [Asset sources and licenses](assets/README.md)

```powershell
cargo run --manifest-path tools/publisher/Cargo.toml -- --bump patch
```

The default output is `publish/<major>.<minor>.<patch>/RustyShare-<version>-x64.msi`. The publisher retains the five newest releases. Publishing requires Git write access to the configured remote.
