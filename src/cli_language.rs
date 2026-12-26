use rarust::Summary;
use std::io::{self, ErrorKind};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Language {
    Spanish,
    English,
}

const HELP_ES: &str = "RARust · RAR 3/4, 5 y 7

  rarust c [--format 3|4|5|7] [--threads N] [--progress] salida.rar archivo [carpeta ...]
  rarust l archivo.rar                         Listar las entradas
  rarust t [--threads N] [--progress] archivo.rar                         Verificar los datos
  rarust x [--threads N] [--progress] archivo.rar carpeta [límite_MiB]    Extraer en una carpeta nueva
  rarust x --include ruta [--include ruta ...] archivo.rar carpeta        Extraer archivos o carpetas completas
  rarust x --selection-stdin archivo.rar carpeta    Leer entradas exactas de stdin, una por línea

Formato predeterminado RAR 5. RAR 3 y 4 comparten formato clásico.
Usa --progress para recibir el avance en stderr.
Hilos de 1 a 32. El valor 0 selecciona la CPU automáticamente.
El límite de extracción predeterminado es 64 GiB. No se sobrescriben destinos.
Los enlaces admitidos se restauran al final. Sin contraseñas ni volúmenes.";

const HELP_EN: &str = "RARust · RAR 3/4, 5 and 7

  rarust c [--format 3|4|5|7] [--threads N] [--progress] output.rar file [folder ...]
  rarust l archive.rar                                               List entries
  rarust t [--threads N] [--progress] archive.rar                     Verify data
  rarust x [--threads N] [--progress] archive.rar folder [limit_MiB]  Extract to a new folder
  rarust x --include path [--include path ...] archive.rar folder    Extract selected files or entire folders
  rarust x --selection-stdin archive.rar folder    Read exact entry names from stdin, one per line

The default is RAR 5. RAR 3 and 4 share the classic format.
Use --progress to send progress updates to stderr.
Choose 1 to 32 threads or 0 for automatic selection.
The default extraction limit is 64 GiB. Existing destinations are never overwritten.
Supported links are restored last. Passwords and multiple volumes are unsupported.";

impl Language {
    fn text(self, es: &'static str, en: &'static str) -> &'static str {
        match self {
            Self::Spanish => es,
            Self::English => en,
        }
    }

    pub(super) fn help(self) -> &'static str {
        self.text(HELP_ES, HELP_EN)
    }

    pub(super) fn limit_error(self) -> &'static str {
        self.text(
            "Límite en MiB incorrecto",
            "Invalid extraction limit in MiB.",
        )
    }

    fn bytes(self, value: u64) -> String {
        if value < 1024 {
            return count(value, "byte");
        }
        let unit = (value.ilog2() / 10).min(6) as usize;
        let amount = value as f64 / (1_u64 << (unit * 10)) as f64;
        let suffix = ["bytes", "KiB", "MiB", "GiB", "TiB", "PiB", "EiB"][unit];
        let result = format!("{amount:.2} {suffix}");
        match self {
            Self::Spanish => result.replace('.', ","),
            Self::English => result,
        }
    }

    pub(super) fn summary(self, command: char, stats: Summary) -> String {
        let mut parts = Vec::new();
        if command == 't' {
            parts.push(
                self.text("Verificación correcta", "Verification successful")
                    .to_owned(),
            );
        }
        if stats.files != 0 || (stats.directories == 0 && stats.links == 0) {
            parts.push(count(stats.files, self.text("archivo", "file")));
        }
        if stats.directories > 0 {
            parts.push(count(stats.directories, self.text("carpeta", "folder")));
        }
        if stats.links != 0 {
            let links = if command == 'x' {
                stats.links - stats.blocked_links
            } else {
                stats.links
            };
            parts.push(count(links, self.text("enlace", "link")));
        }
        let raw = self.bytes(stats.original);
        let rar = self.bytes(stats.archive);
        match command {
            'c' => {
                let mut result = format!("{raw} → {rar}");
                if stats.archive < stats.original {
                    let reduction = 100.0 * (1.0 - stats.archive as f64 / stats.original as f64);
                    result.push_str(&match self {
                        Self::Spanish => format!(" ({reduction:.1} % menos)").replace('.', ","),
                        Self::English => format!(" ({reduction:.1}% smaller)"),
                    });
                }
                parts.push(result);
            }
            'x' if stats.files == 0 => {}
            'x' => parts.push(format!("{rar} → {raw}")),
            _ => parts.push(raw),
        }
        if stats.system_reader {
            parts.push(
                self.text(
                    "PPMd leído con libarchive del sistema",
                    "PPMd decoded with the system libarchive",
                )
                .to_owned(),
            );
        }
        if stats.without_crc != 0 {
            let n = stats.without_crc;
            parts.push(match self {
                Self::Spanish => {
                    format!("Aviso de archivos sin verificar por falta de CRC32 ({n})")
                }
                Self::English => format!(
                    "Warning. Missing CRC32 checksums prevented verification of {}.",
                    count(n, "file")
                ),
            });
        }
        if command != 't'
            && let Some(example) = stats.first_blocked
        {
            let note =
                self.link_warning(command, stats.blocked_links, stats.first_blocked_absolute);
            parts.push(format!(
                "{}. {note}\n{example}",
                self.text("Aviso", "Warning")
            ));
        }
        parts.join(" · ")
    }

    fn link_warning(self, command: char, n: u64, absolute: bool) -> String {
        match (self, command, n, absolute) {
            (Self::Spanish, 'c', 1, true) => "Se guardó una ruta absoluta. No se pudo validar su destino para restaurar el enlace en este Mac.".to_owned(),
            (Self::Spanish, 'c', 1, false) => "Se guardó la ruta de un enlace. No se restaurará porque podría apuntar fuera de la copia.".to_owned(),
            (Self::Spanish, 'c', _, _) => format!("Se guardaron las rutas de {n} enlaces que no se pueden restaurar en este equipo. Primer enlace"),
            (Self::Spanish, _, 1, true) => "Se omitió un enlace externo porque no se pudo validar su destino. La ruta sigue guardada en el RAR.".to_owned(),
            (Self::Spanish, _, 1, false) => "Se omitió un enlace porque podría apuntar fuera de la copia.".to_owned(),
            (Self::Spanish, _, _, _) => format!("Se omitieron {n} enlaces cuyos destinos no se pudieron validar. Primer enlace"),
            (Self::English, 'c', 1, true) => "One link has an absolute path. RARust saved the path and will skip this link during extraction.".to_owned(),
            (Self::English, 'c', 1, false) => "RARust saved this link but will skip it during extraction because it could point outside the destination folder.".to_owned(),
            (Self::English, 'c', _, _) => format!("RARust saved {n} links that it will skip during extraction. The first is shown below."),
            (Self::English, _, 1, true) => "RARust skipped an external link because its target could not be validated. The path remains in the archive.".to_owned(),
            (Self::English, _, 1, false) => "RARust skipped a link that could point outside the destination folder.".to_owned(),
            (Self::English, _, _, _) => format!("RARust skipped {n} links. Only relative links within the destination folder are restored. The first skipped link is shown below."),
        }
    }

    pub(super) fn diagnostic(self, err: &io::Error) -> String {
        match self {
            Self::Spanish if err.kind() == ErrorKind::UnexpectedEof => {
                format!("archivo RAR incompleto o truncado. {err}")
            }
            Self::Spanish => err.to_string(),
            Self::English => english_error(err.kind(), &err.to_string()),
        }
    }
}

fn count(n: u64, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

// La biblioteca conserva sus mensajes en español. Se reconocen plantillas
// completas y se mantienen literales las rutas, incluso si contienen palabras
// que también aparecen en un diagnóstico.
fn english_error(kind: ErrorKind, message: &str) -> String {
    if kind == ErrorKind::InvalidInput
        && (message == HELP_EN || message == Language::English.limit_error())
    {
        return message.to_owned();
    }
    if kind == ErrorKind::AlreadyExists
        && let Some(path) = message
            .strip_prefix("El destino ya existe: ")
            .and_then(|s| s.strip_suffix(". Elige otro nombre."))
    {
        return format!("The destination already exists. Choose a different name.\n{path}");
    }
    if kind == ErrorKind::InvalidData {
        if let Some(path) = message.strip_prefix("Ruta duplicada: ") {
            return format!("Duplicate archive path.\n{path}");
        }
        if let Some(path) = message.strip_prefix("Ruta insegura o no válida: ") {
            return format!("Unsafe or invalid archive path.\n{path}");
        }
        if let Some(limit) = message
            .strip_prefix("El contenido supera el límite de extracción de ")
            .and_then(|s| s.strip_suffix(" MiB"))
            .and_then(|n| n.parse::<u64>().ok())
        {
            return format!("The extracted files would exceed the limit of {limit} MiB.");
        }
    }
    if kind == ErrorKind::Unsupported
        && let Some((context, feature)) = message.rsplit_once("Función no admitida: ")
        && (context.is_empty() || context.ends_with(": "))
        && let Some(reason) = unsupported(feature)
    {
        return format!("{context}{reason}");
    }
    let (context, detail) = message.rsplit_once(": ").unwrap_or(("", message));
    if let Some(reason) = known_detail(detail) {
        return if context.is_empty() {
            reason.to_owned()
        } else {
            format!("{context}: {reason}")
        };
    }
    if context == "PPMd de RAR 3/4 requiere /usr/bin/bsdtar" {
        return format!("Reading RAR 3/4 PPMd data requires /usr/bin/bsdtar.\n{detail}");
    }
    let reason = match kind {
        ErrorKind::UnexpectedEof => "The file is incomplete or truncated.",
        ErrorKind::NotFound => "File or folder not found.",
        ErrorKind::PermissionDenied => "Access denied. Check the file and folder permissions.",
        ErrorKind::AlreadyExists => "The destination already exists. Choose another name.",
        ErrorKind::StorageFull => "There is not enough disk space.",
        ErrorKind::ReadOnlyFilesystem => "The destination is read-only.",
        ErrorKind::IsADirectory => "Select an archive file instead of a folder.",
        ErrorKind::NotADirectory => "The specified path is not a folder.",
        ErrorKind::OutOfMemory => "There is not enough memory.",
        ErrorKind::Unsupported => "RARust does not support this archive feature.",
        ErrorKind::InvalidData => "The archive contains invalid or damaged data.",
        ErrorKind::InvalidInput => "Check the input files and options.",
        _ => "RARust could not complete the operation.",
    };
    if kind == ErrorKind::UnexpectedEof {
        return if context.is_empty() {
            reason.to_owned()
        } else {
            format!("{context}: {reason}")
        };
    }
    format!("{reason}\nTechnical details: {message}")
}

fn unsupported(feature: &str) -> Option<&'static str> {
    Some(match feature {
        "archivo con contraseña"
        | "archivo RAR con contraseña"
        | "cabeceras cifradas"
        | "cabeceras RAR cifradas" => {
            "RARust does not support encrypted or password-protected archives."
        }
        "archivo dividido en volúmenes"
        | "archivo de varios volúmenes"
        | "faltan volúmenes"
        | "faltan volúmenes RAR" => "RARust does not support multi-volume archives.",
        "verificación sin CRC32. Hay datos cuya integridad no se puede comprobar. Se pueden extraer con un aviso" => {
            "Some files have no CRC32 checksum. You can still extract them, but their integrity cannot be verified."
        }
        "diccionario mayor de 8 GiB" | "diccionario RAR fuera de rango (máx. 8 GiB)" => {
            "The archive requires a dictionary larger than the 8 GiB limit."
        }
        "diccionario incompatible con el equipo" => {
            "The archive requires a larger dictionary than this computer supports."
        }
        "parámetros desconocidos de compresión RAR"
        | "versión de compresión distinta de RAR 3/4"
        | "método de compresión RAR clásico desconocido" => {
            "RARust does not support this compression method or version."
        }
        "tipo de filtro RAR desconocido"
        | "filtro RARVM de RAR 3/4"
        | "filtro RARVM con datos globales" => {
            "The archive uses an unsupported compression filter."
        }
        "bloque PPMd de RAR 3/4" => "RARust cannot decode this RAR 3/4 PPMd block.",
        "selecciona la carpeta que contiene el enlace simbólico" => {
            "Select the folder containing the symbolic link."
        }
        "archivo especial que no es un fichero normal" | "dispositivo Unix" => {
            "RARust cannot process this special file or device."
        }
        "redirección distinta de un enlace simbólico Unix" | "atributos de enlace desconocidos" => {
            "The archive contains an unsupported link type."
        }
        "enlace RAR comprimido o demasiado largo" => {
            "The archive contains a compressed link or a link target longer than 4096 bytes."
        }
        "ruta de más de 4096 bytes o 128 niveles" => "A path exceeds 4096 bytes or 128 levels.",
        "más de 100 000 entradas o 32 MiB de nombres" => {
            "The archive exceeds 100,000 entries or 32 MiB of names."
        }
        "más de 32 MiB de nombres y destinos de enlaces" => {
            "Names and link targets exceed 32 MiB."
        }
        "tamaño original desconocido" => "The archive does not specify an original file size.",
        "codificación de nombre RAR distinta de UTF-8 o Unicode" => {
            "The archive uses an unsupported filename encoding."
        }
        _ => return None,
    })
}

fn known_detail(detail: &str) -> Option<&'static str> {
    Some(match detail {
        "Falta la firma RAR" => "This file is not a supported RAR archive.",
        "CRC32 de cabecera incorrecto" | "CRC de cabecera RAR 3/4 incorrecto" => {
            "The archive header failed its CRC check."
        }
        "Cabecera principal incorrecta" | "Cabecera principal RAR 3/4 incorrecta" => {
            "The main archive header is invalid."
        }
        "Datos truncados en el archivo RAR"
        | "Datos truncados en el archivo RAR 3/4"
        | "Bloque comprimido RAR incompleto"
        | "Flujo comprimido RAR 3/4 truncado"
        | "Código truncado al final del bloque RAR" => {
            "The RAR archive is incomplete or truncated."
        }
        "CRC32 incorrecto. Los datos están dañados" => "CRC32 mismatch. The file is damaged.",
        "CRC32 del enlace RAR incorrecto" => "CRC32 mismatch. The link target is damaged.",
        "Control de cabecera de bloque RAR incorrecto" => {
            "A compressed block failed its checksum check."
        }
        "Tamaño incorrecto al descomprimir"
        | "Los datos exceden el tamaño declarado"
        | "El tamaño descomprimido es menor al declarado"
        | "Tamaños incompatibles en entrada sin compresión" => {
            "The file size does not match the archive header."
        }
        "Tamaño o CRC32 incorrecto al leer RAR 3/4 con PPMd" => {
            "Size or CRC32 mismatch in RAR 3/4 PPMd data."
        }
        "No se pudo completar la lectura de RAR 3/4 con PPMd" => {
            "The system reader could not finish reading the RAR 3/4 PPMd data."
        }
        "Elige al menos un archivo o carpeta" => "Select at least one file or folder.",
        "Faltan elementos de la selección en el archivo RAR" => {
            "Some selected items are missing from the archive. Reopen the archive and try again."
        }
        "Selección demasiado grande" => "The selection is too large.",
        "Los datos sólidos previos superan el límite de extracción" => {
            "The preceding data required by this solid archive exceeds the extraction limit."
        }
        "Usa entre 1 y 32 hilos o 0 para selección automática" => {
            "Choose 1 to 32 threads or 0 for automatic selection."
        }
        "Se requiere un nombre de archivo o carpeta UTF-8"
        | "Nombre de archivo con UTF-8 incorrecto" => "File and folder names must use valid UTF-8.",
        "Destino de enlace sin UTF-8" => "The link target must use valid UTF-8.",
        "Destino de enlace vacío, demasiado largo o con caracteres de control" => {
            "The link target is empty, too long or contains control characters."
        }
        "Cambió el tamaño durante la lectura" | "El archivo cambió durante la compresión" => {
            "The source file changed during compression. Try again when it stops changing."
        }
        "No hay memoria para el diccionario RAR" => {
            "There is not enough memory for the RAR dictionary."
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::Language::{English, Spanish};
    use super::*;

    #[test]
    fn localized_counts_sizes_and_ratios() {
        let summary = || Summary {
            files: 1,
            directories: 2,
            links: 1,
            original: 3072,
            archive: 1536,
            ..Summary::default()
        };
        assert_eq!(
            Spanish.summary('c', summary()),
            "1 archivo · 2 carpetas · 1 enlace · 3,00 KiB → 1,50 KiB (50,0 % menos)"
        );
        assert_eq!(
            English.summary('c', summary()),
            "1 file · 2 folders · 1 link · 3.00 KiB → 1.50 KiB (50.0% smaller)"
        );
        assert_eq!(
            English.summary('t', summary()),
            "Verification successful · 1 file · 2 folders · 1 link · 3.00 KiB"
        );
        assert_eq!(English.bytes(0), "0 bytes");
        assert_eq!(English.bytes(1), "1 byte");
    }

    #[test]
    fn warnings_do_not_translate_paths() {
        let example = "Aviso/enlace.txt → /Usuario/Ruta duplicada/archivo.rar";
        let summary = || Summary {
            files: 2,
            links: 1,
            blocked_links: 1,
            first_blocked_absolute: true,
            first_blocked: Some(example.to_owned()),
            without_crc: 1,
            ..Summary::default()
        };
        let en = English.summary('x', summary());
        assert!(en.contains("2 files · 0 links"));
        assert!(en.contains("Warning. Missing CRC32"));
        assert!(en.contains("Warning. RARust skipped"));
        assert!(en.ends_with(example));
        let es = Spanish.summary('x', summary());
        assert!(es.contains("Aviso de archivos sin verificar por falta de CRC32 (1)"));
        assert!(es.ends_with(example));
    }

    #[test]
    fn diagnostics_keep_paths_in_both_languages() {
        let path = "Fotos: Aviso/archivo con contraseña.rar";
        let message = format!("El destino ya existe: {path}. Elige otro nombre.");
        let error = io::Error::new(ErrorKind::AlreadyExists, message.clone());
        assert_eq!(Spanish.diagnostic(&error), message);
        assert!(English.diagnostic(&error).ends_with(path));
        let message = format!("{path}: Función no admitida: archivo con contraseña");
        let translated = english_error(ErrorKind::Unsupported, &message);
        assert_eq!(
            translated,
            format!("{path}: RARust does not support encrypted or password-protected archives.")
        );
        assert_eq!(
            english_error(
                ErrorKind::InvalidData,
                "El contenido supera el límite de extracción de 65536 MiB"
            ),
            "The extracted files would exceed the limit of 65536 MiB."
        );
        let crc = format!("{path}: CRC32 incorrecto. Los datos están dañados");
        assert_eq!(
            english_error(ErrorKind::InvalidData, &crc),
            format!("{path}: CRC32 mismatch. The file is damaged.")
        );
    }
}
