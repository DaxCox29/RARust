import SwiftUI
import UniformTypeIdentifiers

enum Mode: CaseIterable {
    case create, extract

    func name(_ language: Language) -> String {
        self == .create ? language.text("Comprimir", "Compress") : language.text("Extraer", "Extract")
    }

    var symbol: String { self == .create ? "arrow.down.to.line" : "arrow.up.to.line" }
}

enum ArchiveFormat: String, CaseIterable {
    case compatible = "5"
    case classic = "4"
    case modern = "7"

    func name(_ language: Language) -> String {
        self == .classic ? language.text("RAR 3/4 clásico", "RAR 3/4 Classic") : "RAR \(rawValue)"
    }
}

struct CompressionOptions {
    var format = ArchiveFormat.compatible
    var threads = 0
    static let threadCounts = 1...min(32, max(1, ProcessInfo.processInfo.activeProcessorCount))

    func arguments(destination: URL, inputs: [URL]) -> [String] {
        ["c", "--format", format.rawValue, "--threads", String(threads), destination.path]
            + inputs.map(\.path)
    }
}

struct Completed {
    let destination: URL
    let summary: String

    func details(_ language: Language) -> (summary: String, warning: String?) {
        // Los dos resúmenes permiten cambiar de idioma sin repetir la operación.
        let versions = summary.split(separator: "\t", maxSplits: 1)
        let localized = versions.count == 2 ? language.text(String(versions[0]), String(versions[1])) : summary
        if let start = localized.range(of: language.text("Aviso", "Warning."))?.lowerBound {
            return (localized[..<start].trimmingCharacters(in: CharacterSet(charactersIn: " ·")),
                    String(localized[start...]))
        }
        return (localized, nil)
    }
}

@MainActor
final class Workspace: ObservableObject {
    @Published var language: Language = Language(rawValue: UserDefaults.standard.string(forKey: "language") ?? "") ?? .spanish {
        didSet { UserDefaults.standard.set(language.rawValue, forKey: "language") }
    }
    @Published var showHidden = UserDefaults.standard.bool(forKey: "showHidden") {
        didSet { UserDefaults.standard.set(showHidden, forKey: "showHidden") }
    }
    @Published var mode = Mode.create
    @Published var options = CompressionOptions()
    @Published var inputs: [URL] = []
    @Published var archive: URL?
    @Published var selection = IndexSet()
    @Published var listing: Listing? {
        didSet { selection.removeAll() }
    }
    @Published var verified = false
    @Published var completed: Completed?
    @Published var busy: TransferStatus?
    @Published var error: String?

    private let executable = Bundle.main.url(forResource: "rarust", withExtension: nil)

    var empty: Bool { mode == .create ? inputs.isEmpty : archive == nil }

    func clearSelection() {
        completed = nil
        if mode == .create {
            inputs.removeAll()
        } else {
            archive = nil
            listing = nil
            verified = false
        }
    }

    func choose() {
        guard busy == nil else { return }
        let panel = NSOpenPanel()
        panel.title = mode == .create ? language.text("Elegir archivos o carpetas", "Choose files or folders") : language.text("Abrir archivo RAR", "Open RAR archive")
        panel.prompt = mode == .create ? language.text("Añadir", "Add") : language.text("Abrir", "Open")
        panel.showsHiddenFiles = showHidden
        panel.canChooseDirectories = mode == .create
        panel.canChooseFiles = true
        panel.allowsMultipleSelection = mode == .create
        panel.resolvesAliases = false
        if mode == .extract, let rar = UTType(filenameExtension: "rar") {
            panel.allowedContentTypes = [rar]
        }
        if panel.runModal() == .OK {
            select(panel.urls)
        }
    }

    func select(_ urls: [URL]) {
        guard busy == nil, !urls.isEmpty else { return }
        guard urls.allSatisfy({ $0.isFileURL }) else {
            error = language.text("Elige archivos guardados en tu Mac.", "Choose files stored on your Mac.")
            return
        }
        if mode == .create {
            var known = Set(inputs)
            for url in urls {
                let path = url.standardizedFileURL
                if known.insert(path).inserted { inputs.append(path) }
            }
        } else {
            guard urls.count == 1, let path = urls.first, path.pathExtension.lowercased() == "rar" else {
                error = language.text("Elige un solo archivo .rar para ver su contenido.", "Choose one .rar archive to view its contents.")
                return
            }
            run(["l", path.path], title: language.text("Leyendo el archivo…", "Reading archive…")) { output in
                if case .listing(let items) = output {
                    self.archive = path
                    self.listing = items
                    self.verified = false
                }
            }
        }
        completed = nil
    }

    func openFromFinder(_ url: URL) {
        guard busy == nil else { return }
        mode = .extract
        select([url])
    }

    func create() {
        guard !inputs.isEmpty, busy == nil else { return }
        let panel = NSSavePanel()
        panel.showsHiddenFiles = showHidden
        let format = options.format.name(language)
        panel.title = language.text("Crear archivo \(format)", "Create \(format) archive")
        panel.prompt = language.text("Comprimir", "Compress")
        panel.message = language.text("Elige un nombre nuevo. RARust conserva los archivos existentes.", "Choose a new name. RARust keeps existing files.")
        panel.canCreateDirectories = true
        panel.isExtensionHidden = false
        if let rar = UTType(filenameExtension: "rar") { panel.allowedContentTypes = [rar] }
        if let first = inputs.first {
            let base = first.hasDirectoryPath ? first : first.deletingPathExtension()
            let name = inputs.count == 1 ? base.lastPathComponent : language.text("Archivos", "Files")
            let containing = first.deletingLastPathComponent()
            panel.directoryURL = containing
            panel.nameFieldStringValue = availableName(name, ext: ".rar", in: containing)
        }
        guard panel.runModal() == .OK, let url = panel.url else { return }
        guard !FileManager.default.fileExists(atPath: url.path) else {
            error = language.text("Ya existe un archivo con ese nombre. Prueba con otro nombre o ubicación.", "A file with this name already exists. Choose a different name or location.")
            return
        }
        let arguments = options.arguments(destination: url, inputs: inputs)
        run(arguments, title: language.text("Comprimiendo en \(format)…", "Compressing to \(format)…")) { output in
            if case .summary(let summary) = output {
                self.clearSelection()
                self.completed = Completed(destination: url, summary: summary)
            }
        }
    }

    func verify() {
        guard let archive, busy == nil else { return }
        verified = false
        run(["t", "--threads", String(options.threads), archive.path], title: language.text("Verificando la integridad…", "Checking integrity…")) { _ in
            self.verified = true
        }
    }

    func extract() {
        guard let archive, let listing, busy == nil else { return }
        let marked = selection
        let stem = archive.deletingPathExtension().lastPathComponent
        let name = stem.isEmpty || stem.hasPrefix(".") ? language.text("Extraídos", "Extracted") : stem
        let panel = NSOpenPanel()
        panel.showsHiddenFiles = showHidden
        panel.title = marked.isEmpty ? language.text("Extraer todo", "Extract all") : language.text("Extraer selección", "Extract selection")
        panel.prompt = language.text("Extraer aquí", "Extract here")
        let scope = marked.isEmpty ? language.text("Todo el archivo", "Entire archive") : language.text("Selección de \(language.items(marked.count))", "Selection of \(language.items(marked.count))")
        panel.message = scope + "\n" + language.text("Se conservarán las rutas en una carpeta nueva llamada «\(name)» o una variante numerada si ya existe.", "Paths will be preserved in a new folder named “\(name)”, with a number added if that name is taken.")
        panel.directoryURL = archive.deletingLastPathComponent()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.canCreateDirectories = true
        guard panel.runModal() == .OK, let folder = panel.url else { return }
        let target = folder.appendingPathComponent(availableName(name, in: folder), isDirectory: true)
        let title = marked.isEmpty ? language.text("Extrayendo…", "Extracting…") : language.text("Extrayendo selección…", "Extracting selection…")
        run(["x", "--threads", String(options.threads), archive.path, target.path], title: title,
            selection: marked.isEmpty ? nil : (listing, marked)) { output in
            if case .summary(let summary) = output {
                if marked.isEmpty { self.clearSelection() }
                else { self.selection.removeAll() }
                self.completed = Completed(destination: target, summary: summary)
            }
        }
    }

    private func availableName(_ stem: String, ext: String = "", in folder: URL) -> String {
        var candidate = stem + ext
        var suffix = 2
        while FileManager.default.fileExists(atPath: folder.appendingPathComponent(candidate).path) {
            candidate = "\(stem) \(suffix)\(ext)"
            suffix += 1
        }
        return candidate
    }

    private func run(_ args: [String], title: String, selection: (Listing, IndexSet)? = nil,
                     done: @escaping (Engine.Output) -> Void) {
        busy = TransferStatus(title: title)
        let tool = executable
        let language = self.language
        Task {
            let (updates, channel) = AsyncStream<TransferEvent>.makeStream(bufferingPolicy: .bufferingNewest(1))
            let worker = Task.detached(priority: .userInitiated) {
                defer { channel.finish() }
                let paths = selection.map { $0.0.selectedPaths($0.1) }
                return Engine.run(args, executable: tool, language: language, selection: paths) { event in
                    channel.yield(event)
                }
            }
            for await event in updates {
                busy?.accept(event)
            }
            let result = await worker.value
            busy = nil
            if case .failure(let detail) = result {
                error = detail
            } else {
                done(result)
            }
        }
    }
}
