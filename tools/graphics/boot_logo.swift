// Run from the repository root with xcrun swift tools/graphics/boot_logo.swift.
import AppKit

let source = URL(fileURLWithPath: "assets/pectin.svg")
let destination = URL(fileURLWithPath: "platform/bcm2712/pectin.rle")
let width = 336, height = 224

func fail(_ message: String) -> Never {
    fputs("boot_logo: \(message)\n", stderr)
    exit(1)
}

guard let image = NSImage(contentsOf: source), image.isValid,
      image.size.width * CGFloat(height) == image.size.height * CGFloat(width) else {
    fail("Expected a 3:2 image at \(source.path)")
}

// Draw into the same opaque BGRA layout used by the startup framebuffer.
var pixels = [UInt32](repeating: 0, count: width * height)
pixels.withUnsafeMutableBytes { bytes in
    guard let space = CGColorSpace(name: CGColorSpace.sRGB),
          let context = CGContext(data: bytes.baseAddress, width: width, height: height,
                                  bitsPerComponent: 8, bytesPerRow: width * 4, space: space,
                                  bitmapInfo: CGBitmapInfo.byteOrder32Little.rawValue |
                                              CGImageAlphaInfo.premultipliedFirst.rawValue) else {
        fail("Cannot create the boot framebuffer")
    }
    NSGraphicsContext.saveGraphicsState()
    defer { NSGraphicsContext.restoreGraphicsState() }
    NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
    image.draw(in: NSRect(x: 0, y: 0, width: width, height: height))
}

// Build the independent encoder only when regenerating the artwork.
try FileManager.default.createDirectory(atPath: "build/graphics", withIntermediateDirectories: true)
let build = Process()
build.executableURL = URL(fileURLWithPath: "/usr/bin/env")
build.arguments = ["bazelisk", "--ignore_all_rc_files", "build", "--lockfile_mode=error", "-c", "opt",
                   "--repo_env=ASPECT_TOOLS_TELEMETRY=-all", "--symlink_prefix=build/graphics/logo-bazel-",
                   "//crates/tools-image-builder:boot-logo"]
try build.run()
build.waitUntilExit()
guard build.terminationStatus == 0 else { exit(1) }

// The encoder drains the entire frame before returning any output. Keep the
// previous artwork in place until both encoding and the final write succeed.
let encoder = Process(), input = Pipe(), output = Pipe()
encoder.executableURL = URL(fileURLWithPath: "build/graphics/logo-bazel-bin/crates/tools-image-builder/boot-logo")
encoder.standardInput = input
encoder.standardOutput = output
try encoder.run()
try input.fileHandleForWriting.write(contentsOf: pixels.withUnsafeBytes { Data($0) })
try input.fileHandleForWriting.close()
let artwork = try output.fileHandleForReading.readToEnd()
encoder.waitUntilExit()
guard encoder.terminationStatus == 0, let artwork, !artwork.isEmpty else { exit(1) }
try artwork.write(to: destination, options: .atomic)
