import SwiftUI

struct TransferView: View {
    let status: TransferStatus
    let language: Language
    let showHidden: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        let current = status.event
        let scanning = current?.stage == .scan
        VStack(spacing: 13) {
            ring(current?.fraction)
            VStack(spacing: 6) {
                Text(scanning ? language.text("Revisando archivos…", "Scanning files…") : status.title)
                    .font(.system(size: 21, weight: .bold, design: .rounded))
                if let item = current?.displayPath(language: language, showHidden: showHidden) {
                    path(item)
                }
            }
            if let current, current.stage == .work, current.files > 0 {
                HStack(spacing: 8) {
                    if let files = current.fileLabel(language) {
                        Text(verbatim: files)
                    }
                    if let bytes = current.byteLabel(language) {
                        if current.index > 0 { Text("·") }
                        Text(verbatim: bytes)
                    }
                }
                .font(.callout).monospacedDigit()
                .foregroundStyle(.secondary)
            }
            TimelineView(.periodic(from: .now, by: 0.5)) { _ in
                let now = ProcessInfo.processInfo.systemUptime
                HStack(spacing: 28) {
                    time(language.text("Transcurrido", "Elapsed"),
                         TransferStatus.duration(now - status.started, language: language))
                    Divider().frame(height: 32)
                    time(language.text("Tiempo restante estimado", "Estimated time left"),
                         status.remaining(at: now, language: language))
                }
            }
            .padding(.top, 3)
        }
        .multilineTextAlignment(.center)
        .padding(.horizontal, 28)
        .padding(.vertical, 12)
    }

    @ViewBuilder
    private func ring(_ fraction: Double?) -> some View {
        if let fraction {
            let percent = Int(fraction * 100)
            ZStack {
                Circle().stroke(Color.secondary.opacity(0.14), lineWidth: 9)
                Circle()
                    .trim(from: 0, to: fraction)
                    .stroke(LinearGradient(colors: [.rust, .ember], startPoint: .top, endPoint: .bottom),
                            style: StrokeStyle(lineWidth: 9, lineCap: .round))
                    .rotationEffect(.degrees(-90))
                    .animation(reduceMotion ? nil : .linear(duration: 0.1), value: fraction)
                Text(verbatim: language.text("\(percent) %", "\(percent)%"))
                    .font(.system(size: 25, weight: .bold, design: .rounded)).monospacedDigit()
            }
            .frame(width: 100, height: 100)
            .padding(.vertical, 5)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(language.text("Progreso", "Progress"))
            .accessibilityValue(language.text("\(percent) por ciento", "\(percent) percent"))
        } else {
            ProgressView().controlSize(.large)
                .frame(width: 100, height: 110)
                .accessibilityLabel(language.text("Calculando el tamaño", "Calculating size"))
        }
    }

    @ViewBuilder
    private func path(_ item: TransferEvent.DisplayPath) -> some View {
        let labels = VStack(spacing: 3) {
            Text(verbatim: item.filename)
                .font(.system(size: 15, weight: .medium))
                .lineLimit(1).truncationMode(.middle)
            if let directory = item.directory {
                Text(verbatim: directory)
                    .font(.caption)
                    .lineLimit(1).truncationMode(.middle)
                    .foregroundStyle(.secondary)
            }
        }
        .frame(maxWidth: .infinity)
        if let tooltip = item.tooltip {
            labels.help(tooltip)
        } else {
            labels
        }
    }

    private func time(_ title: String, _ value: String) -> some View {
        VStack(spacing: 4) {
            Text(title).font(.caption).foregroundStyle(.secondary)
            Text(value).font(.system(size: 15, weight: .semibold, design: .rounded))
                .monospacedDigit()
        }
        .frame(width: 160)
    }
}
