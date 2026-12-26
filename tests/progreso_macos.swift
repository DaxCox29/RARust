import Foundation

@main
struct ProgressTests {
    static func main() {
        for language in Language.allCases {
            checkTiming(language)
            checkLabels(language)
            checkVisibility(language)
        }
        precondition(TransferEvent(line: "Aviso. Ruta absoluta") == nil)
        precondition(TransferEvent(line: "RARUST\twork\t501\t500\t1\t1\tfuera") == nil)
        precondition(TransferEvent(line: "RARUST\twork\t0\t10\t2\t1\tfuera") == nil)
        precondition(TransferEvent(line: "RARUST\tdone\t0\t0\t0\t0") == nil)
        print("OK  Progreso, tiempos y privacidad en español e inglés")
    }

    static func checkTiming(_ language: Language) {
        var status = TransferStatus(title: language.text("Prueba", "Test"))
        let calculating = language == .spanish ? "Calculando…" : "Calculating…"
        let finishing = language == .spanish ? "Finalizando…" : "Finishing…"
        precondition(status.remaining(at: 0, language: language) == calculating)
        let scan = TransferEvent(line: "RARUST\tscan\t0\t0\t0\t0\tcarpeta")!
        status.accept(scan, at: 1)
        precondition(status.event?.fraction == nil)
        precondition(status.remaining(at: 6, language: language) == calculating)

        let start = TransferEvent(line: "RARUST\twork\t0\t1000\t0\t2\t")!
        status.accept(start, at: 10)
        precondition(status.remaining(at: 10, language: language) == calculating)
        let update = TransferEvent(line: "RARUST\twork\t250\t1000\t1\t2\tmúsica/á 📦.txt")!
        status.accept(update, at: 10.1)
        precondition(status.event?.name == "música/á 📦.txt")
        precondition(status.event?.fraction == 0.25)
        precondition(status.remaining(at: 10.1, language: language) == calculating)
        precondition(status.remaining(at: 12, language: language) == "6 s")

        let almost = TransferEvent(line: "RARUST\twork\t999\t1000\t2\t2\tfin")!
        status.accept(almost, at: 13)
        precondition(status.remaining(at: 13, language: language)
                     == (language == .spanish ? "Menos de 1 s" : "Less than 1 s"))
        let last = TransferEvent(line: "RARUST\twork\t1000\t1000\t2\t2\tfin")!
        status.accept(last, at: 14)
        precondition(status.event?.fraction == 0.99)
        precondition(status.remaining(at: 14, language: language) == finishing)
        let done = TransferEvent(line: "RARUST\tdone\t1000\t1000\t2\t2\t")!
        status.accept(done, at: 15)
        precondition(status.event?.fraction == 1)
        precondition(status.remaining(at: 15, language: language) == finishing)
        precondition(TransferStatus.duration(61, language: language) == "1 min 1 s")
        precondition(TransferStatus.duration(3660, language: language) == "1 h 1 min")
        precondition(TransferStatus.duration(90000, language: language) == "1 d 1 h")
        precondition(TransferStatus.duration(.infinity, language: language)
                     == (language == .spanish ? "Más de un año" : "Over a year"))
    }

    static func checkLabels(_ language: Language) {
        let start = TransferEvent(line: "RARUST\twork\t0\t0\t0\t4\t")!
        precondition(start.fileLabel(language) == nil && start.byteLabel(language) == nil)
        let empty = TransferEvent(line: "RARUST\twork\t0\t0\t2\t4\tvacío")!
        precondition(empty.fraction == 0.25)
        precondition(empty.fileLabel(language) == (language == .spanish ? "Archivo 2 de 4" : "File 2 of 4"))
        precondition(empty.byteLabel(language) == nil)
        let big = TransferEvent(line: "RARUST\twork\t512\t3000000000\t1\t15000\tdatos")!
        let count = language.number(15000)
        let part = language.size(512)
        let full = language.size(3_000_000_000)
        precondition(big.fileLabel(language)
                     == (language == .spanish ? "Archivo 1 de \(count)" : "File 1 of \(count)"))
        precondition(big.byteLabel(language)
                     == (language == .spanish ? "\(part) de \(full)" : "\(part) of \(full)"))
    }

    static func checkVisibility(_ language: Language) {
        for raw in ["RARUST\tscan\t0\t0\t0\t0\tprivado/.clave",
                    "RARUST\twork\t20\t100\t1\t1\t__MACOSX/auxiliar",
                    "RARUST\twork\t20\t100\t1\t1\tcarpeta/.oculta/á 📦.txt"] {
            let event = TransferEvent(line: raw)!
            let hidden = event.displayPath(language: language, showHidden: false)!
            precondition(hidden.filename == (language == .spanish ? "Elemento oculto" : "Hidden item"))
            precondition(hidden.directory == nil && hidden.tooltip == nil)
            let visible = event.displayPath(language: language, showHidden: true)!
            precondition(visible.tooltip == event.name)
            precondition(visible.directory! + "/" + visible.filename == event.name)
        }
        let visible = TransferEvent(line: "RARUST\twork\t20\t100\t1\t1\tMúsica/á 📦.txt")!
            .displayPath(language: language, showHidden: false)!
        precondition(visible.filename == "á 📦.txt" && visible.directory == "Música")
        precondition(visible.tooltip == "Música/á 📦.txt")
        let done = TransferEvent(line: "RARUST\tdone\t0\t0\t0\t0\t")!
        precondition(done.displayPath(language: language, showHidden: false) == nil)
    }
}
