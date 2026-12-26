import Foundation

enum Language: String, CaseIterable, Sendable {
    case spanish = "es"
    case english = "en"

    var locale: Locale { Locale(identifier: self == .spanish ? "es_ES" : "en_US") }

    func text(_ spanish: String, _ english: String) -> String {
        self == .spanish ? spanish : english
    }

    func number(_ count: UInt64) -> String {
        count.formatted(.number.locale(locale))
    }

    func size(_ bytes: UInt64) -> String {
        let units = ["bytes", "KB", "MB", "GB", "TB", "PB", "EB"]
        if bytes == 1 { return "1 byte" }
        var value = Double(bytes), unit = 0
        while value >= 1000, unit + 1 < units.count {
            unit += 1
            value /= 1000
        }
        let amount = value.formatted(.number.precision(.fractionLength(0...2)).locale(locale))
        return "\(amount) \(units[unit])"
    }

    func items(_ count: Int) -> String {
        if count == 1 { return text("1 elemento", "1 item") }
        let n = number(UInt64(count))
        return text("\(n) elementos", "\(n) items")
    }
}

enum ArchiveVisibility {
    static func isHidden(_ path: String) -> Bool {
        path.split(separator: "/").contains { $0.hasPrefix(".") || $0 == "__MACOSX" }
    }
}
