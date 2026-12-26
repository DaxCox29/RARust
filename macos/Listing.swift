import Foundation

/// Una carpeta agrupa una porción contigua del índice, aunque el RAR
/// no contenga una cabecera explícita para cada directorio intermedio.
struct ArchiveItem: Sendable, Identifiable {
    struct ID: Hashable, Sendable {
        let firstEntry: Int
        let prefixBytes: Int
    }

    let id: ID
    let path: String
    let name: String
    let kind: ArchiveEntry.Kind
    let originalSize: UInt64
    let hidden: Bool
    fileprivate let descendants: Range<Int>

    var expandable: Bool { !descendants.isEmpty }

    /// En las carpetas explícitas el primer índice es su cabecera. En las
    /// implícitas coincide con el primer hijo. Los archivos ocupan un índice.
    private var indices: Range<Int> { id.firstEntry..<descendants.upperBound }

    func isSelected(in selection: IndexSet) -> Bool {
        selection.contains(integersIn: indices)
    }

    func hasSelection(in selection: IndexSet) -> Bool {
        selection.intersects(integersIn: indices)
    }

    func setSelected(_ selected: Bool, in selection: inout IndexSet, parents: [ArchiveItem] = []) {
        if selected { selection.insert(integersIn: indices) }
        else { selection.remove(integersIn: indices) }
        // Una carpeta desplegable solo queda marcada si se incluye todo su
        // contenido. No dejar una cabecera suelta al quitar su último hijo.
        for parent in parents.reversed() where parent.id.firstEntry < parent.descendants.lowerBound {
            if selected && selection.contains(integersIn: parent.descendants) {
                selection.insert(parent.id.firstEntry)
            } else {
                selection.remove(parent.id.firstEntry)
            }
        }
    }
}

struct Listing: Sendable {
    let id = UUID()
    private let entries: [ArchiveEntry]
    private let roots: [ArchiveItem]
    private let visibleRoots: [ArchiveItem]
    private let wrapper: ArchiveItem.ID?
    private let contents: [ArchiveItem]?
    var entryCount: Int { entries.count }

    func selectedPaths(_ selection: IndexSet) -> [String] {
        selection.map { index in
            let entry = entries[index]
            return entry.kind == .folder ? String(decoding: entry.key.utf8.dropLast(), as: UTF8.self) : entry.key
        }
    }

    init(entries: [ArchiveEntry]) {
        // La barra final hace que a/, a-1 y a.txt formen grupos separados.
        // Ordenar una vez en el hilo del motor evita construir millones de
        // directorios implícitos al abrir un archivo con rutas profundas.
        let sorted = entries.sorted { $0.key.utf8.lexicographicallyPrecedes($1.key.utf8) }
        self.entries = sorted
        let roots = Self.level(sorted, range: sorted.indices, prefixBytes: 0)
        self.roots = roots
        let visible = roots.filter { !$0.hidden }
        self.visibleRoots = visible
        let candidate = roots.count == 1 ? roots.first : (visible.count == 1 ? visible.first : nil)
        self.wrapper = candidate?.id
        if let candidate, candidate.expandable {
            contents = Self.level(sorted, range: candidate.descendants, prefixBytes: candidate.id.prefixBytes)
        } else {
            contents = nil
        }
    }

    func children(of folder: ArchiveItem?, showHidden: Bool) -> [ArchiveItem] {
        guard let folder else { return showHidden ? roots : visibleRoots }
        guard folder.expandable, showHidden || !folder.hidden else { return [] }
        let items: [ArchiveItem]
        if let contents, folder.id == wrapper {
            items = contents
        } else {
            items = Self.level(entries, range: folder.descendants, prefixBytes: folder.id.prefixBytes)
        }
        return showHidden ? items : items.filter { !$0.hidden }
    }

    /// Abrir directamente el contenido de una única carpeta contenedora.
    /// Mantener la carpeta visible si está vacía o todos sus hijos están ocultos.
    func previewRoot(showHidden: Bool) -> ArchiveItem? {
        let level = showHidden ? roots : visibleRoots
        guard level.count == 1, let folder = level.first, folder.expandable, let contents,
              contents.contains(where: { showHidden || !$0.hidden }) else { return nil }
        return folder
    }

    private static func level(_ entries: [ArchiveEntry], range: Range<Int>, prefixBytes: Int) -> [ArchiveItem] {
        var result = [ArchiveItem]()
        var i = range.lowerBound
        while i < range.upperBound {
            let entry = entries[i]
            let key = entry.key.utf8
            let suffix = key.dropFirst(prefixBytes)
            var end = i + 1
            let path: String
            let name: String
            let folder: Bool
            let explicit: Bool
            if let slash = suffix.firstIndex(of: 47) {
                folder = true
                let prefix = key[...slash]
                path = String(decoding: key[..<slash], as: UTF8.self)
                name = String(decoding: suffix[..<slash], as: UTF8.self)
                explicit = entry.kind == .folder && key.count == prefix.count
                // Buscar el primer elemento que ya no pertenece a este grupo.
                if end < range.upperBound, entries[end].key.utf8.starts(with: prefix) {
                    var high = range.upperBound
                    while end < high {
                        let mid = end + (high - end) / 2
                        if entries[mid].key.utf8.starts(with: prefix) { end = mid + 1 }
                        else { high = mid }
                    }
                }
            } else {
                folder = false
                path = entry.key
                name = String(decoding: suffix, as: UTF8.self)
                explicit = true
            }
            let id = ArchiveItem.ID(firstEntry: i, prefixBytes: path.utf8.count + (folder ? 1 : 0))
            let hidden = (explicit && entry.hidden) || ArchiveVisibility.isHidden(name)
            result.append(ArchiveItem(id: id, path: path, name: name,
                                      kind: folder ? .folder : entry.kind,
                                      originalSize: folder ? 0 : entry.originalSize, hidden: hidden,
                                      descendants: (explicit ? i + 1 : i)..<end))
            i = end
        }
        result.sort {
            if ($0.kind == .folder) != ($1.kind == .folder) { return $0.kind == .folder }
            return $0.name.localizedStandardCompare($1.name) == .orderedAscending
        }
        return result
    }
}
