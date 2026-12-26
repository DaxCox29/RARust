import SwiftUI

// Vector artwork shared by the main window and the icon generator.
struct PackageArt: View {
    var extracting = false
    var decoration = true

    var body: some View {
        Canvas { context, size in
            let scale = min(size.width / 220, size.height / 176)
            context.translateBy(x: (size.width - 220 * scale) / 2,
                                y: (size.height - 176 * scale) / 2)
            context.scaleBy(x: scale, y: scale)

            typealias Point = CGPoint
            func p(_ x: Double, _ y: Double) -> Point { Point(x: x, y: y) }
            func rgb(_ hex: Int) -> Color {
                Color(red: Double(hex >> 16) / 255,
                      green: Double((hex >> 8) & 255) / 255,
                      blue: Double(hex & 255) / 255)
            }
            func shape(_ points: [Point], radius: CGFloat = 0) -> Path {
                var path = Path()
                let a = points.last!, b = points.first!
                path.move(to: p((a.x + b.x) / 2, (a.y + b.y) / 2))
                for i in points.indices {
                    if radius == 0 {
                        path.addLine(to: points[i])
                    } else {
                        path.addArc(tangent1End: points[i],
                                    tangent2End: points[(i + 1) % points.count],
                                    radius: radius)
                    }
                }
                path.closeSubpath()
                return path
            }
            func shade(_ colors: [Int], _ start: Point, _ end: Point) -> GraphicsContext.Shading {
                .linearGradient(Gradient(colors: colors.map(rgb)), startPoint: start, endPoint: end)
            }
            func sparkle(_ x: Double, _ y: Double, _ r: Double, _ color: Int) {
                var path = Path()
                path.move(to: p(x, y - r))
                path.addQuadCurve(to: p(x + r, y), control: p(x + 1, y - 1))
                path.addQuadCurve(to: p(x, y + r), control: p(x + 1, y + 1))
                path.addQuadCurve(to: p(x - r, y), control: p(x - 1, y + 1))
                path.addQuadCurve(to: p(x, y - r), control: p(x - 1, y - 1))
                context.fill(path, with: .color(rgb(color)))
            }
            if decoration {
                sparkle(27, 23, 10, 0xffaf4d)
                sparkle(11, 40, 5, 0xffd597)
                sparkle(203, 58, 7, 0xf58348)
            }
            let mask = shape([p(37, 44), p(110, 12), p(183, 44), p(183, 124),
                              p(110, 157), p(37, 124)], radius: 8)
            context.drawLayer { shadow in
                shadow.addFilter(.blur(radius: 7))
                shadow.fill(shape([p(37, 126), p(112, 99), p(183, 127), p(110, 161)]),
                            with: .color(rgb(0x9a430b).opacity(0.28)))
            }
            context.drawLayer { box in
                box.clip(to: mask)
                box.fill(mask, with: shade([0xffc46a, 0xff9a33], p(86, 12), p(134, 80)))
                box.fill(shape([p(36, 44), p(110, 76), p(110, 159), p(36, 126)]),
                         with: shade([0xff9e37, 0xff6914, 0xf55710], p(60, 43), p(100, 154)))
                box.fill(shape([p(110, 76), p(184, 44), p(184, 126), p(110, 159)]),
                         with: shade([0xf86619, 0xd13b00], p(145, 51), p(160, 148)))
                box.fill(shape([p(37, 44), p(110, 76), p(183, 44), p(110, 78)]),
                         with: .color(.white.opacity(0.38)))
                box.fill(shape([p(110, 76), p(111, 155), p(109, 155)]),
                         with: .color(.white.opacity(0.20)))
                box.fill(shape([p(100, 15), p(102, 14), p(178, 47), p(176, 48)]),
                         with: .color(rgb(0xe06b0b).opacity(0.40)))
                // Tape over the lid and a torn end on the far side.
                box.fill(shape([p(61, 33), p(84, 23), p(158, 55), p(135, 65)]),
                         with: shade([0xfff8df, 0xffe7ae], p(67, 20), p(145, 61)))
                box.fill(shape([p(135, 65), p(158, 55), p(158, 92), p(154, 91), p(150, 96),
                                p(146, 95), p(142, 100), p(138, 99), p(135, 103)]),
                         with: shade([0xffdf99, 0xffbc65], p(143, 60), p(151, 103)))
                // Small shipping label follows the perspective of the front face.
                var label = box
                label.translateBy(x: 48, y: 77)
                label.concatenate(CGAffineTransform(a: 1, b: 0.44, c: 0, d: 1, tx: 0, ty: 0))
                label.fill(Path(roundedRect: CGRect(x: 0, y: 0, width: 40, height: 29),
                                cornerRadius: 3), with: .color(rgb(0xfff7e4)))
                label.fill(Path(CGRect(x: 5, y: 5, width: 16, height: 3)),
                           with: .color(rgb(0xb86024)))
                var x = 5
                for width in [2, 1, 3, 2, 1, 1, 3, 1, 1] {
                    label.fill(Path(CGRect(x: x, y: 12, width: width, height: 12)),
                               with: .color(rgb(0x6b391c)))
                    x += width + 2
                }
            }
            if extracting {
                let badge = Path(ellipseIn: CGRect(x: 139, y: 97, width: 56, height: 56))
                context.drawLayer { badgeContext in
                    badgeContext.addFilter(.shadow(color: .black.opacity(0.18), radius: 5, y: 3))
                    badgeContext.fill(badge, with: shade([0x30b982, 0x068564], p(152, 98), p(178, 151)))
                }
                context.stroke(badge, with: .color(.white), lineWidth: 3.5)
                var arrow = Path()
                arrow.move(to: p(167, 138))
                arrow.addLine(to: p(167, 112))
                arrow.move(to: p(156, 123))
                arrow.addLine(to: p(167, 112))
                arrow.addLine(to: p(178, 123))
                context.stroke(arrow, with: .color(.white),
                               style: StrokeStyle(lineWidth: 5, lineCap: .round, lineJoin: .round))
            }
        }
        .aspectRatio(220 / 176, contentMode: .fit)
        .accessibilityHidden(true)
    }
}
