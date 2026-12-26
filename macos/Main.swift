import SwiftUI

@main
struct RARustApp: App {
    var body: some Scene {
        Window("RARust", id: "main") {
            MainView()
        }
        .windowStyle(.hiddenTitleBar)
        .defaultSize(width: 626, height: 528)
        .windowResizability(.contentMinSize)
        .commands { CommandGroup(replacing: .newItem) {} }
    }
}

extension Color {
    static let rust = Color(red: 0.79, green: 0.26, blue: 0.035)
    static let ember = Color(red: 0.94, green: 0.41, blue: 0.085)
}

struct PrimaryStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 14, weight: .semibold))
            .padding(.horizontal, 20)
            .frame(height: 40)
            .foregroundStyle(.white)
            .background(
                LinearGradient(colors: [Color(red: 0.86, green: 0.32, blue: 0.06), .rust],
                               startPoint: .top, endPoint: .bottom),
                in: RoundedRectangle(cornerRadius: 12, style: .continuous))
            .shadow(color: Color.rust.opacity(0.18), radius: 4, y: 2)
            .brightness(configuration.isPressed ? -0.10 : 0)
    }
}

struct MainView: View {
    @StateObject private var project = Workspace()
    @State private var targeted = false
    @State private var info = false
    @State private var settings = false
    private var language: Language { project.language }
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        VStack(spacing: 18) {
            header
            ZStack {
                RoundedRectangle(cornerRadius: 22, style: .continuous)
                    .fill(scheme == .dark ? Color.white.opacity(0.045) : .white)
                Group {
                    if let busy = project.busy {
                        TransferView(status: busy, language: language, showHidden: project.showHidden)
                    } else if let result = project.completed {
                        finished(result)
                    } else if project.empty {
                        invitation
                    } else {
                        SelectionView(project: project)
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                RoundedRectangle(cornerRadius: 22, style: .continuous)
                    .strokeBorder(targeted ? Color.ember : Color.secondary.opacity(0.30),
                                  style: StrokeStyle(lineWidth: targeted ? 2.5 : 1.3, lineCap: .round,
                                                     dash: project.empty && project.completed == nil ? [6, 6] : []))
                    .allowsHitTesting(false)
            }
            .contentShape(Rectangle())
            .dropDestination(for: URL.self) { urls, _ in
                guard project.busy == nil else { return false }
                if project.mode == .create, project.empty, urls.count == 1,
                   let item = urls.first, !item.hasDirectoryPath, item.pathExtension.lowercased() == "rar" {
                    project.mode = .extract
                }
                project.select(urls)
                return true
            } isTargeted: { targeted = $0 && project.busy == nil }
            footer
        }
        .padding(.horizontal, 26)
        .padding(.top, 12)
        .padding(.bottom, 19)
        .frame(minWidth: 556, minHeight: 482)
        .background(Color(nsColor: .windowBackgroundColor).ignoresSafeArea())
        .environment(\.locale, language.locale)
        .onOpenURL { project.openFromFinder($0) }
        .alert(language.text("No se pudo completar la operación", "Could not complete the operation"),
               isPresented: Binding(get: { project.error != nil }, set: { if !$0 { project.error = nil } })) {
            Button(language.text("Aceptar", "OK")) { project.error = nil }
        } message: { Text(project.error ?? "") }
    }

    private var header: some View {
        HStack {
            Text("RAR\(Text("ust").foregroundColor(.ember))")
                .font(.system(size: 26, weight: .heavy, design: .rounded))
                .tracking(-0.9)
                .accessibilityLabel("RARust")
            Spacer()
            HStack(spacing: 2) {
                ForEach(Mode.allCases, id: \.self) { mode in
                    let active = project.mode == mode
                    Button {
                        if !active {
                            project.completed = nil
                            project.mode = mode
                        }
                    } label: {
                        Label(mode.name(language), systemImage: mode.symbol)
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(active ? .primary : .secondary)
                            .frame(width: 114, height: 32)
                            .background {
                                if active {
                                    Capsule().fill(scheme == .dark ? Color(white: 0.30) : .white)
                                        .shadow(color: .black.opacity(0.11), radius: 2, y: 1)
                                }
                            }
                            .contentShape(Capsule())
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(active ? .isSelected : [])
                }
            }
            .padding(3)
            .background(Color.secondary.opacity(0.13), in: Capsule())
            .disabled(project.busy != nil)
            Button { settings.toggle() } label: {
                Image(systemName: "gearshape")
                    .font(.system(size: 17, weight: .medium))
                    .frame(width: 36, height: 36)
                    .background(Color.secondary.opacity(0.12), in: Circle())
                    .contentShape(Circle())
            }
            .buttonStyle(.plain)
            .help(language.text("Configuración", "Settings"))
            .accessibilityLabel(language.text("Configuración", "Settings"))
            .keyboardShortcut(",", modifiers: .command)
            .disabled(project.busy != nil)
            .popover(isPresented: $settings, arrowEdge: .bottom) {
                PreferencesView(project: project)
            }
        }
    }

    private var invitation: some View {
        let creating = project.mode == .create
        return VStack(spacing: 0) {
            PackageArt(extracting: !creating)
                .frame(width: 184, height: 148)
                .scaleEffect(targeted ? 1.06 : 1)
                .animation(.easeOut(duration: 0.16), value: targeted)
                .padding(.bottom, 12)
            Text(creating ? language.text("Arrastra archivos o carpetas", "Drop files or folders here") : language.text("Arrastra un archivo RAR", "Drop a RAR archive here"))
                .font(.system(size: 23, weight: .bold, design: .rounded))
            Text(creating ? language.text("Agrúpalos en un solo archivo .rar", "Combine them into one .rar archive") : language.text("Revisa el contenido antes de extraerlo", "Preview the contents before extracting"))
                .font(.system(size: 14))
                .foregroundStyle(.secondary)
                .padding(.top, 6)
            Button(action: project.choose) {
                Label(creating ? language.text("Elegir archivos o carpetas…", "Choose files or folders…") : language.text("Elegir archivo RAR…", "Choose a RAR archive…"),
                      systemImage: creating ? "plus" : "folder")
            }
            .buttonStyle(PrimaryStyle())
            .keyboardShortcut("o", modifiers: .command)
            .padding(.top, 23)
        }
    }

    private func finished(_ result: Completed) -> some View {
        let report = result.details(language)
        let warning = report.warning != nil
        let title = project.mode == .create
            ? (warning ? language.text("Archivo creado con avisos", "Archive created with warnings") : language.text("Archivo creado", "Archive created"))
            : (warning ? language.text("Extracción con avisos", "Extracted with warnings") : language.text("Extracción completada", "Extraction complete"))
        return VStack(spacing: warning ? 9 : 12) {
            Image(systemName: warning ? "exclamationmark.triangle.fill" : "checkmark.circle.fill")
                .font(.system(size: warning ? 40 : 52))
                .foregroundStyle(warning ? Color.ember : .green)
            Text(title)
                .font(.system(size: 23, weight: .bold, design: .rounded))
            Text(result.destination.lastPathComponent).font(.headline).lineLimit(2).truncationMode(.middle)
            let details = VStack(spacing: 6) {
                if let message = report.warning {
                    let parts = message.split(separator: "\n", maxSplits: 1)
                    Text(verbatim: String(parts[0])).fontWeight(.medium)
                    if parts.count == 2 {
                        Text(verbatim: String(parts[1]))
                            .font(.system(size: 12, design: .monospaced))
                            .foregroundStyle(.secondary)
                    }
                }
                if !report.summary.isEmpty {
                    Text(report.summary).foregroundStyle(.secondary)
                }
            }
            .textSelection(.enabled)
            .fixedSize(horizontal: false, vertical: true)
            ViewThatFits(in: .vertical) {
                details
                ScrollView { details.frame(maxWidth: .infinity) }
            }
            Button {
                NSWorkspace.shared.activateFileViewerSelecting([result.destination])
            } label: {
                Label(language.text("Mostrar en Finder", "Show in Finder"), systemImage: "folder")
            }
            .buttonStyle(PrimaryStyle())
            .padding(.top, 10)
            Button(project.mode == .extract && project.listing != nil
                   ? language.text("Volver al archivo", "Back to archive")
                   : language.text("Volver al inicio", "Back to start")) { project.completed = nil }
                .buttonStyle(.link)
        }
        .multilineTextAlignment(.center)
        .padding(24)
    }

    private var footer: some View {
        HStack {
            Label(language.text("Todo se procesa en este Mac", "Everything is processed on this Mac"), systemImage: "lock")
            Spacer()
            Button { info.toggle() } label: {
                HStack(spacing: 5) {
                    Text(language.text("Formatos y compatibilidad", "Formats and compatibility"))
                    Image(systemName: "info.circle")
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .popover(isPresented: $info) {
                VStack(alignment: .leading, spacing: 9) {
                    Text(language.text("Al comprimir", "When compressing")).font(.headline)
                    Text(language.text("Tras elegir los archivos puedes cambiar el formato. RAR 5 es el predeterminado. RAR 3 y 4 comparten el formato clásico. RAR 7 requiere un lector compatible.", "Choose a format after adding files. RAR 5 is the default. RAR 3 and 4 share the classic format. RAR 7 requires a compatible reader."))
                    Text(language.text("Hilos de CPU permite elegir el modo automático o fijar un límite para comprimir, verificar y extraer.", "Choose automatic CPU threads or set a limit for compression, verification and extraction."))
                    Text(language.text("Al abrir un archivo", "When opening an archive")).font(.headline)
                    Text(language.text("RARust detecta RAR 3, 4, 5 y 7 para listar, verificar y extraer. Algunas variantes no son compatibles, incluidos los archivos cifrados y los divididos en volúmenes.", "RARust detects RAR 3, 4, 5 and 7 for browsing, verification and extraction. Some variants are unsupported, including encrypted and multi-volume archives."))
                    Text(language.text("Los bloques independientes de RAR 5 y 7 pueden extraerse en paralelo. Los archivos sólidos y RAR 3/4 se leen en orden. Para PPMd clásico se usa libarchive de macOS.", "RAR 5 and 7 independent blocks can be extracted in parallel. Solid archives and RAR 3/4 are read sequentially. Classic PPMd uses the macOS libarchive."))
                    Text(language.text("Marca las casillas para extraer solo la selección. Cada carpeta incluye su contenido oculto. En archivos sólidos puede ser necesario leer datos anteriores sin guardarlos.", "Use the checkboxes to extract just your selection. Folders include hidden items. Solid archives may require reading earlier data without saving it."))
                    Text(language.text("Se restauran los enlaces relativos internos y los enlaces bin/python3 al intérprete de Apple validado en este Mac. Se avisa si se omiten otros enlaces externos.", "RARust restores internal relative links and bin/python3 links to a validated Apple interpreter on this Mac. It reports other external links that were skipped."))
                    Text(language.text("La aplicación extrae hasta 64 GiB en una carpeta nueva.", "The app extracts up to 64 GiB into a new folder.")).foregroundStyle(.secondary)
                }
                .font(.body)
                .fixedSize(horizontal: false, vertical: true)
                .frame(width: 355)
                .padding(18)
            }
        }
        .font(.system(size: 12, weight: .medium))
        .foregroundStyle(.secondary)
        .padding(.horizontal, 4)
    }
}

private struct PreferencesView: View {
    @ObservedObject var project: Workspace
    @Environment(\.dismiss) private var dismiss
    private var language: Language { project.language }

    var body: some View {
        VStack(alignment: .leading, spacing: 17) {
            HStack {
                Text(language.text("Configuración", "Settings"))
                    .font(.system(size: 18, weight: .bold, design: .rounded))
                Spacer()
                Button { dismiss() } label: {
                    Image(systemName: "xmark.circle.fill").font(.system(size: 17)).foregroundStyle(.secondary)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(language.text("Cerrar", "Close"))
                .keyboardShortcut(.cancelAction)
            }
            VStack(alignment: .leading, spacing: 8) {
                Label(language.text("Idioma", "Language"), systemImage: "globe")
                    .font(.headline)
                Picker(language.text("Idioma", "Language"), selection: $project.language) {
                    Text(verbatim: "Español").tag(Language.spanish)
                    Text(verbatim: "English").tag(Language.english)
                }
                .pickerStyle(.segmented).labelsHidden()
            }
            Divider()
            VStack(alignment: .leading, spacing: 8) {
                Toggle(isOn: $project.showHidden) {
                    Label(language.text("Mostrar archivos ocultos", "Show hidden files"), systemImage: "eye")
                        .font(.headline)
                }
                .toggleStyle(.switch).tint(.ember)
                Text(language.text("Solo cambia la vista previa. Al comprimir o extraer una carpeta se incluyen también sus elementos ocultos.",
                                   "Only changes the preview. Compressing or extracting a folder includes its hidden items."))
                    .font(.callout).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .frame(width: 310, alignment: .leading)
        .padding(20)
    }
}

private struct EngineControls: View {
    @Binding var options: CompressionOptions
    let creating: Bool
    let language: Language

    var body: some View {
        HStack(spacing: 12) {
            if creating {
                VStack(alignment: .leading, spacing: 3) {
                    Text(language.text("Formato", "Format")).font(.caption).foregroundStyle(.secondary)
                    Picker(language.text("Formato", "Format"), selection: $options.format) {
                        ForEach(ArchiveFormat.allCases, id: \.self) { format in
                            Text(format.name(language)).tag(format)
                        }
                    }
                    .frame(width: 145)
                    .help(language.text("RAR 5 es el formato predeterminado. RAR 3 y RAR 4 comparten el formato clásico.", "RAR 5 is the default. RAR 3 and 4 share the classic format."))
                }
            }
            VStack(alignment: .leading, spacing: 3) {
                Text(language.text("Hilos de CPU", "CPU threads")).font(.caption).foregroundStyle(.secondary)
                Picker(language.text("Hilos de CPU", "CPU threads"), selection: $options.threads) {
                    Text(language.text("Automático", "Automatic")).tag(0)
                    ForEach(CompressionOptions.threadCounts, id: \.self) { count in
                        Text(count == 1 ? language.text("1 hilo", "1 thread") : language.text("\(count) hilos", "\(count) threads")).tag(count)
                    }
                }
                .frame(width: 125)
                .help(creating ? language.text("Máximo de hilos para comprimir.", "Maximum compression threads.") : language.text("Máximo de hilos al verificar y extraer bloques independientes.", "Maximum threads for verifying and extracting independent blocks."))
            }
        }
        .pickerStyle(.menu)
        .labelsHidden()
    }
}

private struct SelectionView: View {
    @ObservedObject var project: Workspace
    private var creating: Bool { project.mode == .create }
    private var language: Language { project.language }

    var body: some View {
        let root = project.listing?.previewRoot(showHidden: project.showHidden)
        let top = project.listing?.children(of: root, showHidden: project.showHidden) ?? []
        let count = creating ? project.inputs.count : top.count
        let quantity = language.items(count)
        let subtitle = creating ? quantity : (root.map { "\($0.name)  /  \(quantity)" } ?? quantity)
        let partial = !creating && !project.selection.isEmpty
        let extractTitle = partial ? language.text("Extraer selección…", "Extract selection…")
                                   : language.text("Extraer todo…", "Extract all…")
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(creating ? language.text("Selección", "Selection") : project.archive?.lastPathComponent ?? "")
                        .font(.headline).lineLimit(1).truncationMode(.middle)
                    if partial {
                        let marked = language.items(project.selection.count)
                        Text(verbatim: language.text("Selección · \(marked)", "Selection · \(marked)"))
                            .font(.caption.weight(.medium)).foregroundStyle(Color.ember)
                            .lineLimit(1)
                            .help(language.text("Se cuentan las carpetas y todos los elementos marcados dentro de ellas, incluidos los ocultos.", "Includes marked folders and all selected items inside them, including hidden items."))
                    } else {
                        Text(verbatim: subtitle).font(.caption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                    }
                }
                Spacer()
                if creating {
                    Button(language.text("Añadir…", "Add…"), systemImage: "plus", action: project.choose)
                        .keyboardShortcut("o", modifiers: .command)
                } else if partial {
                    Button(language.text("Desmarcar todo", "Deselect all")) { project.selection.removeAll() }
                        .buttonStyle(.link)
                        .help(language.text("Quitar todas las marcas, incluso en carpetas cerradas", "Clear all checkmarks, even in collapsed folders"))
                }
                Button(creating ? language.text("Vaciar", "Clear") : language.text("Cerrar", "Close"), action: project.clearSelection)
            }
            .padding(.horizontal, 18)
            .frame(height: 63)
            Divider()
            if creating {
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach(project.inputs, id: \.self) { url in
                            HStack(spacing: 10) {
                                Image(nsImage: NSWorkspace.shared.icon(forFile: url.path))
                                    .resizable().frame(width: 26, height: 26)
                                VStack(alignment: .leading, spacing: 3) {
                                    Text(url.lastPathComponent).lineLimit(1).truncationMode(.middle)
                                    Text(url.deletingLastPathComponent().path)
                                        .font(.caption).foregroundStyle(.secondary)
                                        .lineLimit(1).truncationMode(.middle)
                                }
                                Spacer()
                                Button {
                                    project.inputs.removeAll { $0 == url }
                                } label: {
                                    Image(systemName: "xmark.circle.fill")
                                        .foregroundStyle(.secondary)
                                        .font(.system(size: 15))
                                }
                                .buttonStyle(.plain)
                                .help(language.text("Quitar de la selección", "Remove from selection"))
                                .accessibilityLabel(language.text("Quitar \(url.lastPathComponent)", "Remove \(url.lastPathComponent)"))
                            }
                            .frame(height: 48)
                            .help(url.path)
                            Divider().opacity(0.5)
                        }
                    }
                    .padding(.horizontal, 18)
                }
            } else if let listing = project.listing {
                ArchiveTree(listing: listing, language: language, showHidden: project.showHidden, top: top, selection: $project.selection)
                    .id(listing.id)
            }
            Divider()
            HStack {
                EngineControls(options: $project.options, creating: creating, language: language)
                if !creating {
                    Spacer()
                    if project.verified {
                        Label(language.text("Integridad verificada", "Integrity verified"), systemImage: "checkmark.circle.fill")
                            .foregroundStyle(.green)
                    } else {
                        Button(language.text("Verificar", "Verify"), systemImage: "checkmark.shield", action: project.verify)
                            .controlSize(.large)
                            .help(language.text("Verificar todo el archivo RAR", "Verify the entire archive"))
                    }
                }
                Spacer()
                Button {
                    if creating { project.create() } else { project.extract() }
                } label: {
                    Label(creating ? language.text("Comprimir…", "Compress…") : extractTitle, systemImage: project.mode.symbol)
                }
                .buttonStyle(PrimaryStyle())
                .keyboardShortcut(.return, modifiers: [])
            }
            .padding(.horizontal, 18)
            .frame(height: 70)
        }
    }
}
