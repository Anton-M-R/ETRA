import AppKit

let directory = URL(fileURLWithPath: CommandLine.arguments[1])
for size in [16, 32, 128, 256, 512] {
    for scale in [1, 2] {
        let pixels = size * scale
        let image = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels,
                                     bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                                     colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        NSGraphicsContext.saveGraphicsState()
        let context = NSGraphicsContext(bitmapImageRep: image)!
        NSGraphicsContext.current = context
        context.cgContext.scaleBy(x: CGFloat(pixels) / 100, y: CGFloat(pixels) / 100)
        let tile = NSBezierPath(roundedRect: NSRect(x: 6, y: 6, width: 88, height: 88), xRadius: 20, yRadius: 20)
        NSGradient(starting: NSColor(srgbRed: 0.04, green: 0.21, blue: 0.28, alpha: 1),
                   ending: NSColor(srgbRed: 0.08, green: 0.52, blue: 0.54, alpha: 1))!.draw(in: tile, angle: 90)
        let mark = NSBezierPath()
        mark.move(to: NSPoint(x: 70, y: 71))
        mark.line(to: NSPoint(x: 31, y: 71))
        mark.line(to: NSPoint(x: 31, y: 29))
        mark.line(to: NSPoint(x: 70, y: 29))
        mark.move(to: NSPoint(x: 31, y: 50))
        mark.line(to: NSPoint(x: 57, y: 50))
        mark.lineWidth = 8
        mark.lineCapStyle = .round
        mark.lineJoinStyle = .round
        NSColor.white.setStroke()
        mark.stroke()
        NSColor(srgbRed: 0.49, green: 1, blue: 0.85, alpha: 1).setFill()
        NSBezierPath(ovalIn: NSRect(x: 53, y: 43, width: 14, height: 14)).fill()
        NSGraphicsContext.restoreGraphicsState()
        let suffix = scale == 1 ? "" : "@2x"
        try image.representation(using: .png, properties: [:])!
            .write(to: directory.appending(path: "icon_\(size)x\(size)\(suffix).png"))
    }
}
