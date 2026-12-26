import Foundation

struct TransferEvent: Sendable {
    enum Stage: String, Sendable { case scan, work, done }

    struct DisplayPath: Sendable {
        let filename: String
        let directory: String?
        let tooltip: String?
    }

    let stage: Stage
    let bytes: UInt64
    let total: UInt64
    let index: UInt64
    let files: UInt64
    let name: String

    init?(line: String) {
        let fields = line.split(separator: "\t", maxSplits: 6, omittingEmptySubsequences: false)
        guard fields.count == 7, fields[0] == "RARUST",
              let phase = Stage(rawValue: String(fields[1])),
              let bytes = UInt64(fields[2]), let total = UInt64(fields[3]), bytes <= total,
              let index = UInt64(fields[4]), let files = UInt64(fields[5]), index <= files else { return nil }
        self.stage = phase
        self.bytes = bytes
        self.total = total
        self.index = index
        self.files = files
        self.name = String(fields[6])
    }

    var fraction: Double? {
        if stage == .done { return 1 }
        guard stage == .work else { return nil }
        // El último 1 % queda reservado para la comprobación y el cierre.
        if total > 0 { return min(0.99, Double(bytes) / Double(total)) }
        if files > 0 { return min(0.99, Double(max(1, index) - 1) / Double(files)) }
        return nil
    }

    // El nombre que se oculta tampoco debe llegar a la ayuda ni a VoiceOver.
    func displayPath(language: Language, showHidden: Bool) -> DisplayPath? {
        guard !name.isEmpty else { return nil }
        if !showHidden && ArchiveVisibility.isHidden(name) {
            return DisplayPath(filename: language.text("Elemento oculto", "Hidden item"),
                               directory: nil, tooltip: nil)
        }
        let split = name.lastIndex(of: "/")
        return DisplayPath(
            filename: split.map { String(name[name.index(after: $0)...]) } ?? name,
            directory: split.map { String(name[..<$0]) },
            tooltip: name
        )
    }

    func fileLabel(_ language: Language) -> String? {
        guard stage == .work, index > 0 else { return nil }
        let position = language.number(index)
        let count = language.number(files)
        return language.text("Archivo \(position) de \(count)", "File \(position) of \(count)")
    }

    func byteLabel(_ language: Language) -> String? {
        guard stage == .work, total > 0 else { return nil }
        let current = language.size(bytes)
        let full = language.size(total)
        return language.text("\(current) de \(full)", "\(current) of \(full)")
    }
}

struct TransferStatus {
    let title: String
    let started = ProcessInfo.processInfo.systemUptime
    private(set) var event: TransferEvent?
    private var processingStarted: TimeInterval?

    init(title: String) {
        self.title = title
    }

    mutating func accept(_ value: TransferEvent, at now: TimeInterval = ProcessInfo.processInfo.systemUptime) {
        if value.stage == .work, processingStarted == nil { processingStarted = now }
        event = value
    }

    // La exploración del árbol no interviene en el cálculo de velocidad.
    func remaining(at now: TimeInterval, language: Language) -> String {
        let calculating = language.text("Calculando…", "Calculating…")
        guard let event else { return calculating }
        if event.stage == .done || (event.total > 0 && event.bytes == event.total) {
            return language.text("Finalizando…", "Finishing…")
        }
        guard let processingStarted else { return calculating }
        let elapsed = now - processingStarted
        guard elapsed >= 0.35, event.bytes > 0 else { return calculating }
        let estimate = Double(event.total - event.bytes) / Double(event.bytes) * elapsed
        if estimate < 1 { return language.text("Menos de 1 s", "Less than 1 s") }
        return Self.duration(estimate.rounded(.up), language: language)
    }

    static func duration(_ seconds: TimeInterval, language: Language) -> String {
        guard seconds.isFinite, seconds < 86_400 * 365 else {
            return language.text("Más de un año", "Over a year")
        }
        let n = Int(max(0, seconds))
        if n >= 86_400 { return "\(n / 86_400) d \(n / 3600 % 24) h" }
        if n >= 3600 { return "\(n / 3600) h \(n / 60 % 60) min" }
        if n >= 60 { return "\(n / 60) min \(n % 60) s" }
        return "\(n) s"
    }
}
