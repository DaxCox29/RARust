import Foundation

@main
struct ListingTests {
    static func listing(_ rows: [(ArchiveEntry.Kind, String)]) -> Listing {
        let entries = rows.enumerated().map { index, row in
            let line = "\(row.0.rawValue)\t0\t0\t\(row.1)"
            return ArchiveEntry(line[...], id: index)!
        }
        return Listing(entries: entries)
    }

    static func backup() {
        // Los hijos pueden aparecer antes de sus carpetas, o sin cabecera de carpeta.
        let archive = listing([
            (.file, "backup/cuentas/.next/dev/índice.json"),
            (.file, "backup/cuentas/.env.local"),
            (.file, "backup/cuentas/informe.final.txt"),
            (.link, "backup/cuentas/atajo"),
            (.file, "backup/.DS_Store"),
            (.folder, "backup/proyectos"),
            (.folder, "backup/cuentas"),
            (.folder, "backup/fotos"),
            (.file, "backup/documentos/東京 📦.txt"),
            (.folder, "backup"),
            (.file, ".DS_Store")
        ])
        precondition(archive.entryCount == 11)
        precondition(archive.children(of: nil, showHidden: false).map(\.name) == ["backup"])
        precondition(archive.children(of: nil, showHidden: true).map(\.name) == ["backup", ".DS_Store"])
        precondition(archive.previewRoot(showHidden: true) == nil)
        let root = archive.previewRoot(showHidden: false)!
        precondition(root.path == "backup" && root.kind == .folder)
        let folders = archive.children(of: root, showHidden: false)
        precondition(folders.map(\.name) == ["cuentas", "documentos", "fotos", "proyectos"])
        precondition(folders.allSatisfy { $0.kind == .folder })
        precondition(archive.children(of: root, showHidden: true).last?.name == ".DS_Store")
        precondition(archive.children(of: folders[2], showHidden: true).isEmpty)
        let documents = archive.children(of: folders[1], showHidden: false)
        precondition(documents.map(\.path) == ["backup/documentos/東京 📦.txt"])

        let visible = archive.children(of: folders[0], showHidden: false)
        precondition(visible.map(\.name) == ["atajo", "informe.final.txt"])
        precondition(visible[0].kind == .link && visible[1].kind == .file)
        let all = archive.children(of: folders[0], showHidden: true)
        precondition(Set(all.map(\.name)) == [".next", ".env.local", "atajo", "informe.final.txt"])
        precondition(all.first?.path == "backup/cuentas/.next" && all.first?.kind == .folder)
        let dev = archive.children(of: all[0], showHidden: true)
        precondition(dev.map(\.name) == ["dev"])
        precondition(archive.children(of: dev[0], showHidden: true).map(\.name) == ["índice.json"])
    }

    static func rootsAndPrefixes() {
        precondition(listing([]).previewRoot(showHidden: false) == nil)
        precondition(listing([(.file, "único")]).previewRoot(showHidden: false) == nil)
        precondition(listing([(.folder, "vacía")]).previewRoot(showHidden: false) == nil)
        let hidden = listing([(.file, "carpeta/.env.local")])
        precondition(hidden.previewRoot(showHidden: false) == nil)
        precondition(hidden.previewRoot(showHidden: true)?.name == "carpeta")

        let archive = listing([
            (.file, "a.txt"), (.file, "a-1/otro"), (.file, "a/10.txt"),
            (.file, "a/2.txt"), (.folder, "a/z10"), (.folder, "a/z2")
        ])
        precondition(archive.previewRoot(showHidden: false) == nil)
        let root = archive.children(of: nil, showHidden: false)
        precondition(root.map(\.name) == ["a", "a-1", "a.txt"])
        precondition(archive.children(of: root[0], showHidden: false).map(\.name)
                     == ["z2", "z10", "2.txt", "10.txt"])
        precondition(archive.children(of: root[1], showHidden: false).map(\.path) == ["a-1/otro"])
    }

    static func manyEntries() {
        let count = 2_501
        let archive = listing((1...count).reversed().map { (.file, "datos/parte\($0).bin") })
        let folder = archive.previewRoot(showHidden: false)!
        let files = archive.children(of: folder, showHidden: false)
        precondition(archive.entryCount == count && files.count == count)
        precondition(files.map(\.name) == (1...count).map { "parte\($0).bin" })
        var marked = IndexSet()
        folder.setSelected(true, in: &marked)
        precondition(archive.selectedPaths(marked).count == count && marked.rangeView.count == 1)
        files[10].setSelected(false, in: &marked, parents: [folder])
        precondition(!folder.isSelected(in: marked) && marked.count == count - 1)
        precondition(!archive.selectedPaths(marked).contains("datos/parte11.bin"))
    }

    static func selection() {
        let archive = listing([
            (.file, "b/東京 📦.txt"), (.file, "a/.oculto"), (.folder, "a"),
            (.folder, "a/sub"), (.file, "a/sub/uno"), (.link, "a/sub/dos"),
            (.folder, "vacía"), (.file, "a.txt")
        ])
        var marked = IndexSet()
        let top = archive.children(of: nil, showHidden: false)
        let (a, b, empty, file) = (top[0], top[1], top[2], top[3])
        let sub = archive.children(of: a, showHidden: false)[0]
        let link = archive.children(of: sub, showHidden: false)[0]
        precondition(archive.selectedPaths(marked).isEmpty)
        a.setSelected(true, in: &marked)
        precondition(a.isSelected(in: marked) && link.isSelected(in: marked))
        precondition(archive.selectedPaths(marked) == ["a", "a/.oculto", "a/sub", "a/sub/dos", "a/sub/uno"])
        // Seleccionar otra vez un elemento ya incluido no duplica archivos.
        sub.setSelected(true, in: &marked, parents: [a])
        precondition(marked.count == 5)
        link.setSelected(false, in: &marked, parents: [a, sub])
        precondition(a.hasSelection(in: marked) && !a.isSelected(in: marked))
        precondition(sub.hasSelection(in: marked) && !sub.isSelected(in: marked))
        precondition(archive.selectedPaths(marked) == ["a/.oculto", "a/sub/uno"])
        link.setSelected(true, in: &marked, parents: [a, sub])
        precondition(a.isSelected(in: marked) && marked.count == 5)
        b.setSelected(true, in: &marked)
        empty.setSelected(true, in: &marked)
        file.setSelected(true, in: &marked)
        a.setSelected(false, in: &marked)
        precondition(archive.selectedPaths(marked) == ["a.txt", "b/東京 📦.txt", "vacía"])
        precondition(!a.hasSelection(in: marked))
        file.setSelected(false, in: &marked)
        empty.setSelected(false, in: &marked)
        archive.children(of: b, showHidden: false)[0].setSelected(false, in: &marked, parents: [b])
        precondition(marked.isEmpty)
    }

    static func checkEngine(_ executable: URL) throws {
        let fm = FileManager.default
        let temp = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try fm.createDirectory(at: temp, withIntermediateDirectories: false)
        defer { try? fm.removeItem(at: temp) }

        // Supera a la vez 2.000 entradas y 2 MiB de texto TSV sin archivos grandes.
        let root = temp.appendingPathComponent("datos")
        let components = ["datos"] + ["a", "b", "c"].map { String(repeating: $0, count: 180) }
        let leaf = components.dropFirst().reduce(root) { $0.appendingPathComponent($1) }
        try fm.createDirectory(at: leaf, withIntermediateDirectories: true)
        let suffix = String(repeating: "📦", count: 32) + ".txt"
        let names = (1...3_200).map { "índice-\($0)-" + suffix }
        for name in names {
            try Data().write(to: leaf.appendingPathComponent(name))
        }
        let archive = temp.appendingPathComponent("listado.rar")
        let created = Engine.run(["c", archive.path, root.path], executable: executable,
                                 language: .spanish) { _ in }
        guard case .summary = created else {
            preconditionFailure("No se pudo crear el RAR sintético. \(created)")
        }
        for language in [Language.spanish, .english] {
            let output = Engine.run(["l", archive.path], executable: executable,
                                    language: language) { _ in }
            guard case let .listing(index) = output else {
                preconditionFailure("No se pudo listar el RAR sintético. \(output)")
            }
            precondition(index.entryCount == names.count + components.count)
            var parent: ArchiveItem?
            for component in components {
                let children = index.children(of: parent, showHidden: false)
                precondition(children.map(\.name) == [component])
                parent = children[0]
            }
            let items = index.children(of: parent, showHidden: false)
            precondition(items.map(\.name) == names)
            if language == .spanish {
                var marked = IndexSet()
                parent!.setSelected(true, in: &marked)
                items[1].setSelected(false, in: &marked, parents: [parent!])
                let destination = temp.appendingPathComponent("salida")
                let result = Engine.run(["x", archive.path, destination.path],
                                        executable: executable, language: language,
                                        selection: index.selectedPaths(marked)) { _ in }
                guard case .summary = result else {
                    preconditionFailure("Error al extraer por la tubería. \(result)")
                }
                let target = components.reduce(destination) { $0.appendingPathComponent($1) }
                let actual = try fm.contentsOfDirectory(atPath: target.path)
                precondition(Set(actual) == Set(names).subtracting([names[1]]))
                print("OK  Extracción desde Swift de 3.199 archivos con más de 2 MiB de rutas")
            }
        }
        print("OK  Listado completo de 3.204 entradas en español e inglés")
    }

    static func main() throws {
        let flags = Listing(entries: [
            ArchiveEntry("carpeta\t0\t0\tsecreto\t1", id: 0)!,
            ArchiveEntry("archivo\t99\t40\tsecreto/hijo.txt\t0", id: 1)!,
            ArchiveEntry("archivo\t1\t1\tvisible\t0", id: 2)!,
            ArchiveEntry("archivo\t1\t1\tinvisible\t1", id: 3)!
        ])
        precondition(flags.children(of: nil, showHidden: false).map(\.name) == ["visible"])
        precondition(flags.children(of: nil, showHidden: true).count == 3)
        backup()
        rootsAndPrefixes()
        manyEntries()
        selection()
        print("OK  Carpetas, ocultos, enlaces, Unicode y orden natural")
        print("OK  Selección múltiple, carpetas implícitas y desmarcado parcial")
        if let path = CommandLine.arguments.dropFirst().first {
            try checkEngine(URL(fileURLWithPath: path))
        }
    }
}
