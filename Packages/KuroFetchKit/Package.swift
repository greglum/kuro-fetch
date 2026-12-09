// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "KuroFetchKit",
    platforms: [
        .macOS(.v15),
        .iOS(.v18),
    ],
    products: [
        .library(
            name: "KuroFetchKit",
            targets: ["KuroFetchKit"]
        ),
    ],
    dependencies: [
        .package(url: "https://github.com/greglum/shelfwake.git", exact: "0.1.0"),
    ],
    targets: [
        .binaryTarget(
            name: "KuroFetchFFIBinary",
            path: "Frameworks/KuroFetchFFI.xcframework"
        ),
        .target(
            name: "KuroFetchFFI",
            dependencies: [
                .target(name: "KuroFetchFFIBinary", condition: .when(platforms: [.macOS])),
            ],
            path: "Sources/KuroFetchFFI",
            sources: ["Generated/kuro_fetch_ffi.swift", "FFIBridgeMarker.swift"]
        ),
        .target(
            name: "KuroFetchKit",
            dependencies: [
                .product(name: "Shelfwake", package: "shelfwake"),
                .target(name: "KuroFetchFFI", condition: .when(platforms: [.macOS])),
            ],
            path: "Sources/KuroFetchKit",
            resources: [
                .process("Resources"),
            ]
        ),
        .testTarget(
            name: "KuroFetchKitTests",
            dependencies: ["KuroFetchKit"],
            path: "Tests/KuroFetchKitTests"
        ),
    ]
)
