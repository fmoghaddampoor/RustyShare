# Build and install

- After changing RustyShare, build the Windows release, create an MSI, and install it locally before marking the work complete.
- Run `cargo run --locked --manifest-path tools/publisher/Cargo.toml -- --local` from the repository root. Verify that the installed binaries match the build and that RustyShare is running from its installed location.

# Asset licensing

- Use RustyShare-original artwork for app, tray, installer, and browser icons. Reuse the source-drawn graphics in this repository.
- Do not bundle proprietary fonts, icon packs, audio, sample media, or models. Use redistributable open fonts for app text and exported images. Native Windows controls can use the platform's default style.
- Before adding an external asset, verify distribution rights at the upstream source. Record its pinned revision, source, and license, and include the required notices in every installer that ships it.
