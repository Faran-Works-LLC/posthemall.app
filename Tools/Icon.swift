// Package the approved transparent logo for the app and site without redrawing it.
import AppKit

let graphics = URL(fileURLWithPath: "graphics", isDirectory: true)
let source = graphics.appendingPathComponent("Fold.png")
guard let mark = NSBitmapImageRep(data: try Data(contentsOf: source))?.cgImage else {
    fatalError("Cannot load graphics/Fold.png")
}
for folder in ["AppIcon.iconset", "web", "icons"] {
    try FileManager.default.createDirectory(at: graphics.appendingPathComponent(folder), withIntermediateDirectories: true)
}

func exportPNG(_ name: String, pixels: Int, tile: Bool) throws {
    let side = CGFloat(pixels)
    let ctx = CGContext(data: nil, width: pixels, height: pixels, bitsPerComponent: 8,
                        bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    ctx.interpolationQuality = .high
    let frame = CGRect(x: 0, y: 0, width: side, height: side)
    if tile {
        // Keep the mark legible against both light and dark desktops.
        let inset = pixels <= 32 ? 0.035 * side : 0.085 * side
        let shape = frame.insetBy(dx: inset, dy: inset)
        let radius = shape.width * 0.23
        ctx.saveGState()
        ctx.setShadow(offset: CGSize(width: 0, height: -side * 0.015),
                      blur: side * 0.025, color: CGColor(gray: 0, alpha: 0.22))
        ctx.setFillColor(CGColor(gray: 1, alpha: 1))
        ctx.addPath(CGPath(roundedRect: shape, cornerWidth: radius, cornerHeight: radius, transform: nil))
        ctx.fillPath()
        ctx.restoreGState()
    }
    ctx.draw(mark, in: frame)
    let bitmap = NSBitmapImageRep(cgImage: ctx.makeImage()!)
    try bitmap.representation(using: .png, properties: [:])!.write(to: graphics.appendingPathComponent(name))
}

try exportPNG("web/fold.png", pixels: 128, tile: false)
try exportPNG("web/favicon.png", pixels: 32, tile: true)
for dim in [16, 32, 128, 256, 512] {
    for scale in [1, 2] {
        let suffix = scale == 2 ? "@2x" : ""
        try exportPNG("AppIcon.iconset/icon_\(dim)x\(dim)\(suffix).png", pixels: dim * scale, tile: true)
    }
}
