// swift-tools-version:5.10
// The Apple Intelligence helper for FilmCraft's AI Auto Edit: Apple's on-device foundation model
// (FoundationModels, macOS 26+) plans edits, and Apple Vision labels frames. FilmCraft runs it as
// a child process and talks JSON over stdin / stdout (crates/ai-edit/src/native.rs).
import PackageDescription

let package = Package(
    name: "filmcraft-apple-ai",
    platforms: [.macOS(.v13)],
    targets: [
        .executableTarget(name: "filmcraft-apple-ai", path: "Sources/filmcraft-apple-ai")
    ]
)
