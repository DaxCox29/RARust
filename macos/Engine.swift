import Foundation

struct ArchiveEntry: Identifiable, Sendable {
    enum Kind: String, Sendable {
        case file = "archivo"
        case folder = "carpeta"
        case link = "enlace"

        var symbol: String {
            switch self {
            case .file: "doc"
            case .folder: "folder.fill"
            case .link: "link"
            }
        }
    }

    let id: Int
    let kind: Kind
    let originalSize: UInt64
    let hidden: Bool
    let key: String

    init?(_ line: Substring, id: Int) {
        let fields = line.utf8.split(separator: 9, omittingEmptySubsequences: false)
        guard fields.count == 4 || fields.count == 5,
              let original = UInt64(String(decoding: fields[1], as: UTF8.self)),
              UInt64(String(decoding: fields[2], as: UTF8.self)) != nil,
              let kind = Kind(rawValue: String(decoding: fields[0], as: UTF8.self)),
              !fields[3].isEmpty else { return nil }
        self.id = id
        self.kind = kind
        self.originalSize = original
        self.hidden = fields.count == 5 && fields[4].elementsEqual([49])
        let path = String(decoding: fields[3], as: UTF8.self)
        self.key = kind == .folder ? path + "/" : path
    }
}

enum Engine {
    enum Output: Sendable {
        case listing(Listing)
        case summary(String)
        case failure(String)
    }

    static func run(_ arguments: [String], executable: URL?, language: Language,
                    selection: [String]? = nil,
                    onProgress: @Sendable (TransferEvent) -> Void) -> Output {
        guard let executable else {
            return .failure(language.text("No se encontró el motor de RARust en la aplicación.", "The RARust engine is missing from the app."))
        }
        let process = Process()
        process.executableURL = executable
        let listing = arguments.first == "l"
        var environment = ProcessInfo.processInfo.environment
        environment["RARUST_LANG"] = language.rawValue
        if listing { environment["RARUST_LIST_ATTRIBUTES"] = "1" }
        else { environment["RARUST_BILINGUAL_SUMMARY"] = "1" }
        process.environment = environment
        let reporting = ["c", "t", "x"].contains(arguments.first ?? "")
        var command = arguments
        if reporting { command.insert("--progress", at: 1) }
        if selection != nil { command.insert("--selection-stdin", at: 1) }
        process.arguments = command
        let pipe = Pipe()
        process.standardOutput = pipe
        process.standardError = pipe
        let input = selection == nil ? nil : Pipe()
        if let input { process.standardInput = input }
        else { process.standardInput = FileHandle.nullDevice }
        do {
            try process.run()
            // El motor consume la lista completa antes de publicar el progreso.
            // Evita los límites del sistema para argumentos y las rutas temporales.
            if let input, let selection {
                let writer = input.fileHandleForWriting
                defer { try? writer.close() }
                _ = fcntl(writer.fileDescriptor, F_SETNOSIGPIPE, 1)
                try writer.write(contentsOf: Data(selection.joined(separator: "\n").utf8))
            }
        } catch {
            if process.isRunning {
                process.terminate()
                process.waitUntilExit()
            }
            return .failure(error.localizedDescription)
        }

        // Límites del motor: 100 000 entradas y 32 MiB de nombres.
        // Leer por líneas evita truncar el índice o duplicarlo en forma de texto.
        var entries = [ArchiveEntry]()
        var diagnostics = Data(), pending = Data()
        var invalidListing = false
        func record(_ bytes: Data) {
            diagnostics.append(bytes.prefix(64 * 1024 - diagnostics.count))
        }

        // availableData entrega cada actualización sin esperar a llenar 64 KiB.
        // Una lectura puede terminar a mitad de un nombre UTF-8 o traer varias líneas.
        while true {
            let chunk = pipe.fileHandleForReading.availableData
            if chunk.isEmpty { break }
            pending.append(chunk)
            while let end = pending.firstIndex(of: 10) {
                let line = String(decoding: pending[..<end], as: UTF8.self)
                if listing, entries.count < 100_000, let entry = ArchiveEntry(line[...], id: entries.count) {
                    entries.append(entry)
                } else if reporting, let event = TransferEvent(line: line) {
                    onProgress(event)
                } else {
                    if listing { invalidListing = true }
                    record(pending[...end])
                }
                pending.removeSubrange(...end)
            }
            if pending.count > 16 * 1024 {
                if listing { invalidListing = true }
                record(pending)
                pending.removeAll(keepingCapacity: true)
            }
        }
        record(pending)
        process.waitUntilExit()
        let message = String(decoding: diagnostics, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
        guard process.terminationReason == .exit && process.terminationStatus == 0 else {
            return .failure(message.isEmpty
                ? language.text("El motor se detuvo sin completar la operación.", "The engine stopped before finishing.")
                : String(message.suffix(1200)))
        }
        guard listing else { return .summary(message) }
        guard !invalidListing, pending.isEmpty else {
            return .failure(language.text("No se pudo leer el índice completo del archivo.", "Could not read the entire archive index."))
        }
        return .listing(Listing(entries: entries))
    }
}
