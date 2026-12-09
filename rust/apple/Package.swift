// swift-tools-version:5.9
import PackageDescription

// The Rust core for the Kotlin Toolchain's `localSwiftPackage` (clang module `VmateFfi`).
// scripts/build-rust-ios.sh builds VmateFfi.xcframework (gitignored).
let package = Package(
    name: "VmateFfi",
    platforms: [.iOS(.v14)],
    products: [.library(name: "VmateFfi", targets: ["VmateFfi"])],
    targets: [.binaryTarget(name: "VmateFfi", path: "VmateFfi.xcframework")]
)
