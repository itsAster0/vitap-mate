// swift-tools-version: 5.9
import PackageDescription
let package = Package(
  name: "core",
  platforms: [
    .iOS("16.0")
  ],
  products: [
    .library(
      name: "core",
      type: .none,
      targets: ["core"]
    )
  ],
  dependencies: [
    .package(
      path: "../../../../rust/apple"
    )
  ],
  targets: [
    .target(
      name: "core",
      dependencies: [
        .product(
          name: "VmateFfi",
          package: "apple"
        )
      ]
    )
  ]
)
