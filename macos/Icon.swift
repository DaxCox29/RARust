import SwiftUI

@main
struct Icon {
    @MainActor
    static func main() throws {
        let appIcon = ZStack {
            RoundedRectangle(cornerRadius: 193, style: .continuous)
                .fill(LinearGradient(colors: [.white, Color(red: 1, green: 0.91, blue: 0.80)],
                                     startPoint: .top, endPoint: .bottom))
                .shadow(color: .black.opacity(0.20), radius: 15, y: 12)
                .frame(width: 824, height: 824)
            PackageArt(decoration: false).frame(width: 950, height: 760).offset(y: 10)
        }.frame(width: 1024, height: 1024)
        let renderer = ImageRenderer(content: appIcon)
        guard let image = renderer.cgImage,
              let png = NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])
        else { throw CocoaError(.fileWriteUnknown) }
        try png.write(to: URL(fileURLWithPath: CommandLine.arguments[1]))
    }
}
