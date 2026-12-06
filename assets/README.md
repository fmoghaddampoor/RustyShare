# Asset sources

- RustyShare draws its app icon, installer artwork, and toolbar icons in source. Capture sounds are synthesized in the app. The browser extension uses the browser's default extension icon.
- The app, annotation renderer, and emoji stamps use redistributable open fonts. [Font sources and notices](fonts/README.md)
- Earlier installers built with WiX include WiX 3.14.1 components under the Microsoft Reciprocal License. [WiX source and release](https://github.com/wixtoolset/wix3/releases/tag/wix3141rtm) · [License](WiX-LICENSE.txt)
- The installer includes ONNX Runtime 1.24.4 with its MIT license and third-party notices. It includes the pinned U2NETP model with the upstream Apache-2.0 license. [ONNX Runtime](https://github.com/microsoft/onnxruntime/tree/v1.24.4) · [U-2-Net license](https://github.com/NathanUA/U-2-Net/blob/89d9a2e60d4e114de742feb17ea62445f1c9f4e5/LICENSE) · [Model package](https://github.com/danielgatis/rembg/releases/tag/v0.0.0)
- FFmpeg setup downloads a checksum-verified build on demand. The MSI does not contain FFmpeg. [FFmpeg licensing](https://ffmpeg.org/legal.html) · [Windows build source](https://github.com/GyanD/codexffmpeg)
