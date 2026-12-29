// Dessine mac/fond-dmg.tiff, le fond de la fenêtre d'installation (1x et 2x) :
//   swiftc outils/fond-dmg.swift -o /tmp/fond && /tmp/fond mac/fond-dmg.tiff
// Le Finder écrit les noms des icônes en noir ou en blanc selon le mode du Mac :
// le dégradé reste à mi-chemin pour que les deux se lisent.
import AppKit
let size = NSSize(width: 660, height: 440)
func color(_ hex: Int, _ alpha: CGFloat = 1) -> NSColor {
    NSColor(srgbRed: CGFloat(hex >> 16) / 255, green: CGFloat(hex >> 8 & 255) / 255,
            blue: CGFloat(hex & 255) / 255, alpha: alpha)
}
func text(_ s: String, _ y: CGFloat, _ size: CGFloat, _ weight: NSFont.Weight, _ alpha: CGFloat) {
    let style = NSMutableParagraphStyle()
    style.alignment = .center
    (s as NSString).draw(in: NSRect(x: 20, y: y, width: 620, height: size * 1.5), withAttributes: [
        .font: NSFont.systemFont(ofSize: size, weight: weight),
        .foregroundColor: color(0xffffff, alpha), .paragraphStyle: style,
    ])
}
func draw() {
    let all = NSRect(origin: .zero, size: size)
    NSGradient(colorsAndLocations: (color(0x5b6fd6), 0), (color(0x8a68c4), 0.52), (color(0xb8639f), 1))!
        .draw(in: all, angle: 20)
    text("Drag Spotilight into Applications", 34, 21, .semibold, 1)
    text("Glisse Spotilight dans Applications", 64, 13, .regular, 0.85)
    // Flèche entre les deux icônes, centrées à 195 de haut.
    let arrow = NSBezierPath()
    arrow.move(to: NSPoint(x: 290, y: 195))
    arrow.line(to: NSPoint(x: 368, y: 195))
    arrow.move(to: NSPoint(x: 344, y: 171))
    arrow.line(to: NSPoint(x: 368, y: 195))
    arrow.line(to: NSPoint(x: 344, y: 219))
    arrow.lineWidth = 7
    arrow.lineCapStyle = .round
    arrow.lineJoinStyle = .round
    color(0xffffff, 0.92).setStroke()
    arrow.stroke()
    // Avertissement de macOS au premier lancement.
    color(0x1c1440, 0.30).setFill()
    NSBezierPath(roundedRect: NSRect(x: 60, y: 324, width: 540, height: 56), xRadius: 14, yRadius: 14).fill()
    text("Blocked by macOS? System Settings → Privacy & Security → Open Anyway", 333, 12, .medium, 1)
    text("Bloquée par macOS ? Réglages Système → Confidentialité et sécurité → Ouvrir quand même", 353, 11, .regular, 0.85)
}
let reps = [1, 2].map { scale -> NSBitmapImageRep in
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 660 * scale, pixelsHigh: 440 * scale,
                               bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                               colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        .retagging(with: .sRGB)!
    let cg = NSGraphicsContext(bitmapImageRep: rep)!.cgContext
    cg.scaleBy(x: CGFloat(scale), y: CGFloat(scale))
    cg.translateBy(x: 0, y: size.height)
    cg.scaleBy(x: 1, y: -1)
    NSGraphicsContext.current = NSGraphicsContext(cgContext: cg, flipped: true)
    draw()
    rep.size = size
    return rep
}
let data = NSBitmapImageRep.representationOfImageReps(in: reps, using: .tiff, properties: [.compressionMethod: NSBitmapImageRep.TIFFCompression.lzw.rawValue])!
try data.write(to: URL(fileURLWithPath: CommandLine.arguments[1]))
