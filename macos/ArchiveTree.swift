import SwiftUI

/// Usar una lista plana de filas visibles evita construir vistas SwiftUI
/// para los miles de elementos que cuelgan de cada carpeta cerrada.
struct ArchiveTree: View {
    let listing: Listing
    let language: Language
    let showHidden: Bool
    let top: [ArchiveItem]
    @Binding var selection: IndexSet
    @State private var open: [ArchiveItem.ID: [ArchiveItem]] = [:]
    @State private var loading: Set<ArchiveItem.ID> = []

    private struct Row: Identifiable {
        let item: ArchiveItem
        let parents: [ArchiveItem]
        var id: ArchiveItem.ID { item.id }
    }

    private var rows: [Row] {
        var result = [Row]()
        func visit(_ items: [ArchiveItem], parents: [ArchiveItem]) {
            for item in items where showHidden || !item.hidden {
                result.append(Row(item: item, parents: parents))
                if let children = open[item.id] {
                    visit(children, parents: parents + [item])
                }
            }
        }
        visit(top, parents: [])
        return result
    }

    var body: some View {
        if top.isEmpty {
            VStack(spacing: 9) {
                Image(systemName: listing.entryCount == 0 ? "folder" : "eye.slash")
                    .font(.title).foregroundStyle(.secondary)
                Text(listing.entryCount == 0
                     ? language.text("El archivo está vacío", "The archive is empty")
                     : language.text("Todos los elementos están ocultos", "All items are hidden"))
                    .font(.headline)
                if listing.entryCount > 0 {
                    Text(language.text("Puedes mostrarlos en Configuración.", "Show them in Settings."))
                        .foregroundStyle(.secondary)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ScrollView {
                LazyVStack(spacing: 0) {
                    ForEach(rows) { row in
                        let item = row.item
                        let expanded = open[item.id] != nil
                        let pending = loading.contains(item.id)
                        HStack(spacing: 9) {
                            checkbox(row)
                            if item.expandable {
                                Button { toggle(item) } label: {
                                    label(item, expanded: expanded, pending: pending)
                                }
                                .buttonStyle(.plain)
                                .accessibilityLabel(item.name)
                                .accessibilityValue(expanded
                                    ? language.text("Carpeta desplegada", "Expanded folder")
                                    : language.text("Carpeta contraída", "Collapsed folder"))
                                .accessibilityHint(expanded
                                    ? language.text("Contraer", "Collapse")
                                    : language.text("Desplegar", "Expand"))
                                .help(item.path)
                            } else {
                                Button { select(row, !item.isSelected(in: selection)) } label: {
                                    label(item, expanded: false, pending: false)
                                }
                                .buttonStyle(.plain)
                                .accessibilityHint(language.text("Cambiar selección", "Toggle selection"))
                                .help(item.path)
                            }
                        }
                        .padding(.leading, min(CGFloat(row.parents.count) * 18, 200))
                        Divider().opacity(0.5)
                    }
                }
                .padding(.horizontal, 18)
            }
        }
    }

    private func select(_ row: Row, _ selected: Bool) {
        if selected ? row.item.isSelected(in: selection) : !row.item.hasSelection(in: selection) { return }
        var parents = row.parents
        // La carpeta contenedora puede haber sido marcada antes de ocultar
        // los archivos de sistema y entrar automáticamente en ella.
        if !selected, let root = listing.previewRoot(showHidden: showHidden) {
            parents.insert(root, at: 0)
        }
        row.item.setSelected(selected, in: &selection, parents: parents)
    }

    private func checkbox(_ row: Row) -> some View {
        let item = row.item
        // Dos valores agregados bastan para que la casilla nativa muestre
        // el estado mixto sin crear un Binding por cada archivo de la carpeta.
        let any = Binding(get: { item.hasSelection(in: selection) }, set: { select(row, $0) })
        let all = Binding(get: { item.isSelected(in: selection) }, set: { select(row, $0) })
        let title = language.text("Seleccionar \(item.name)", "Select \(item.name)")
        return Toggle("", sources: [all, any], isOn: \.self)
            .toggleStyle(.checkbox)
            .labelsHidden()
            .accessibilityLabel(title)
            .help(item.expandable
                ? language.text("Incluir toda la carpeta, también los elementos ocultos",
                                "Include the entire folder, including hidden items")
                : title)
    }

    private func label(_ item: ArchiveItem, expanded: Bool, pending: Bool) -> some View {
        HStack(spacing: 9) {
            ZStack {
                if pending {
                    ProgressView().controlSize(.small)
                } else if item.expandable {
                    Image(systemName: "chevron.right")
                        .font(.system(size: 11, weight: .semibold))
                        .rotationEffect(.degrees(expanded ? 90 : 0))
                        .foregroundStyle(.secondary)
                }
            }
            .frame(width: 13)
            Image(systemName: item.kind.symbol)
                .foregroundStyle(item.kind == .folder ? Color.ember : .secondary)
                .font(.system(size: 16)).frame(width: 19)
            Text(verbatim: item.name)
                .fontWeight(item.kind == .folder ? .medium : .regular)
                .lineLimit(1).truncationMode(.middle)
            if item.hidden {
                Image(systemName: "eye.slash").font(.caption)
                    .foregroundStyle(.secondary)
                    .accessibilityLabel(language.text("Oculto", "Hidden"))
            }
            Spacer(minLength: 4)
            Group {
                switch item.kind {
                case .file:
                    Text(language.size(item.originalSize)).monospacedDigit()
                case .link:
                    Text(language.text("Enlace simbólico", "Symbolic link"))
                case .folder:
                    if let children = open[item.id] {
                        let count = showHidden ? children.count : children.lazy.filter { !$0.hidden }.count
                        Text(count == 0 && !children.isEmpty
                            ? language.text("Sin elementos visibles", "No visible items")
                            : language.items(count))
                    } else if !item.expandable {
                        Text(language.text("Vacía", "Empty"))
                    }
                }
            }
            .font(.callout).foregroundStyle(.secondary).fixedSize()
        }
        .frame(height: 36)
        .contentShape(Rectangle())
    }

    private func toggle(_ item: ArchiveItem) {
        if open.removeValue(forKey: item.id) != nil { return }
        guard loading.insert(item.id).inserted else { return }
        let index = listing
        Task {
            let children = await Task.detached(priority: .userInitiated) {
                index.children(of: item, showHidden: true)
            }.value
            loading.remove(item.id)
            open[item.id] = children
        }
    }
}
