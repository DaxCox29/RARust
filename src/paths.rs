use crate::{invalid, unsupported};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::Path;

/// Solo rutas relativas portables. Se aplica el mismo criterio al crear y al leer.
#[derive(Default)]
pub(crate) struct Names {
    seen: HashSet<String>,
    bytes: usize,
}

impl Names {
    pub(crate) fn account_target(&mut self, target: &str) -> io::Result<()> {
        validate_target(target)?;
        self.bytes += target.len();
        if self.bytes > 32 * 1024 * 1024 {
            return Err(unsupported(
                "más de 32 MiB de nombres y destinos de enlaces",
            ));
        }
        Ok(())
    }

    pub(crate) fn add(&mut self, name: &str) -> io::Result<()> {
        if name.len() > 4096 || name.split('/').count() > 128 {
            return Err(unsupported("ruta de más de 4096 bytes o 128 niveles"));
        }
        if name.contains(['\\', ':'])
            || name.chars().any(char::is_control)
            || name.split('/').any(|s| matches!(s, "" | "." | ".."))
        {
            return Err(invalid(format!("Ruta insegura o no válida: {name:?}")));
        }
        self.bytes += name.len();
        if self.bytes > 32 * 1024 * 1024 || self.seen.len() >= 100_000 {
            return Err(unsupported("más de 100 000 entradas o 32 MiB de nombres"));
        }
        if !self.seen.insert(name.to_lowercase()) {
            return Err(invalid(format!("Ruta duplicada: {name}")));
        }
        Ok(())
    }
}

/// Los destinos de enlaces se guardan literalmente, incluso si no se pueden
/// activar. No se usan como rutas para leer el contenido durante la creación.
pub(crate) fn validate_target(target: &str) -> io::Result<()> {
    if target.is_empty() || target.len() > 4096 || target.chars().any(char::is_control) {
        return Err(invalid(
            "Destino de enlace vacío, demasiado largo o con caracteres de control",
        ));
    }
    Ok(())
}

/// Solo se admiten retrocesos iniciales y dentro de la raíz. En "a/..",
/// a podría ser otro enlace y el resultado real diferir del cálculo léxico.
pub(crate) fn internal_link(name: &str, target: &str) -> bool {
    if !cfg!(unix) || target.starts_with('/') || target.contains(['\\', ':']) {
        return false;
    }
    let mut depth = name.matches('/').count();
    let mut descending = false;
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." if descending || depth == 0 => return false,
            ".." => depth -= 1,
            _ => descending = true,
        }
    }
    true
}

pub(crate) fn restorable_link(name: &str, target: &str) -> bool {
    if internal_link(name, target) {
        return true;
    }
    #[cfg(target_os = "macos")]
    if Path::new(name).ends_with("bin/python3") {
        return apple_python(target);
    }
    false
}

/// Los entornos virtuales de macOS apuntan al intérprete de Apple. Comprobar
/// únicamente rutas conocidas, nunca consultar rutas arbitrarias del RAR.
#[cfg(target_os = "macos")]
fn apple_python(target: &str) -> bool {
    use std::os::unix::fs::MetadataExt;
    const TOOLS: &str = "/Library/Developer/CommandLineTools/usr/bin/python3";
    const SYSTEM: &str = "/usr/bin/python3";
    if !matches!(target, TOOLS | SYSTEM) {
        return false;
    }
    let Ok(real) = fs::canonicalize(target) else {
        return false;
    };
    // El lanzador de Command Line Tools suele ser también un enlace.
    if real != Path::new(target)
        && !(target == TOOLS
            && real.starts_with(
                "/Library/Developer/CommandLineTools/Library/Frameworks/Python3.framework/Versions",
            )
            && real
                .file_name()
                .is_some_and(|v| v.as_encoded_bytes().starts_with(b"python3")))
    {
        return false;
    }
    // Tanto el ejecutable como sus directorios deben ser de root y estar
    // protegidos contra escritura por otros usuarios.
    real.ancestors()
        .chain(Path::new(target).ancestors().skip(1))
        .all(|path| {
            fs::symlink_metadata(path).is_ok_and(|m| {
                m.uid() == 0
                    && m.mode() & 0o022 == 0
                    && if path == real {
                        m.is_file() && m.mode() & 0o111 != 0
                    } else {
                        m.is_dir()
                    }
            })
        })
}

/// Ruta que se busca en el índice de carpetas para marcar enlaces a directorios.
pub(crate) fn target_name(name: &str, target: &str) -> Option<String> {
    if !internal_link(name, target) {
        return None;
    }
    let mut components: Vec<_> = name.split('/').collect();
    components.pop();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                components.pop()?;
            }
            _ => components.push(part),
        }
    }
    Some(components.join("/"))
}

pub(crate) fn new_file(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

pub(crate) fn new_dir(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

pub(crate) fn ensure_parents(root: &Path, name: &str, directory: bool) -> io::Result<()> {
    let mut path = root.to_owned();
    let mut parts = name.split('/').peekable();
    while let Some(part) = parts.next() {
        if !directory && parts.peek().is_none() {
            break;
        }
        path.push(part);
        match new_dir(&path) {
            Ok(()) => {}
            Err(e)
                if e.kind() == ErrorKind::AlreadyExists
                    && fs::symlink_metadata(&path)?.is_dir() => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

pub(crate) fn destination_error(path: &Path, e: io::Error) -> io::Error {
    if e.kind() == ErrorKind::AlreadyExists {
        io::Error::new(
            e.kind(),
            format!(
                "El destino ya existe: {}. Elige otro nombre.",
                path.display()
            ),
        )
    } else {
        crate::context(&path.display().to_string(), e)
    }
}
