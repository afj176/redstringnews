// swift-tools-version: 6.0
// Red String News for macOS. NewsroomKit and Checks also build on Linux so the core can be
// compiled and checked off a Mac; the app itself (SwiftUI) builds on macOS only.
import PackageDescription

var targets: [Target] = [
    .target(
        name: "CSQLite",
        path: "Sources/CSQLite",
        exclude: [],
        sources: ["sqlite3.c", "sqlite-vec.c"],
        publicHeadersPath: "include",
        cSettings: [
            .define("SQLITE_ENABLE_FTS5"),
            .define("SQLITE_CORE"),
            .define("SQLITE_THREADSAFE", to: "2"),
            .define("SQLITE_DQS", to: "0"),
            .define("SQLITE_VEC_STATIC"),
            .unsafeFlags(["-Wno-everything"]),
        ]
    ),
    .target(
        name: "NewsroomKit",
        dependencies: ["CSQLite"],
        resources: [.copy("Shared")]
    ),
    .executableTarget(name: "Checks", dependencies: ["NewsroomKit"]),
    // Interface logic without SwiftUI (strings, tokens, formatting, layout maths): builds on Linux too.
    .target(name: "RedStringUI"),
    .testTarget(name: "RedStringUITests", dependencies: ["RedStringUI"]),
]
var products: [Product] = [
    .library(name: "NewsroomKit", targets: ["NewsroomKit"]),
    .executable(name: "Checks", targets: ["Checks"]),
]
#if os(macOS)
targets.append(.executableTarget(
    name: "RedStringNews",
    dependencies: ["NewsroomKit", "RedStringUI"],
    swiftSettings: [.swiftLanguageMode(.v5)]
))
products.append(.executable(name: "RedStringNews", targets: ["RedStringNews"]))
#endif

let package = Package(
    name: "RedStringNews",
    platforms: [.macOS(.v14)],
    products: products,
    targets: targets
)
