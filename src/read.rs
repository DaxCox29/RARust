mod legacy;
mod ppm;
mod selection;
use crate::crc::Crc;
use crate::decoder::{self, Decoder};
use crate::format::{MAGIC, read_header, u32le, vint};
use crate::legacy_decode::LegacyDecoder;
use crate::paths::{self, Names};
use crate::{Format, Progress, parallel};
use crate::{Summary, context, invalid, unsupported};
use selection::Plan;
pub use selection::Selection;
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

#[derive(Debug)]
pub struct Entry {
    pub name: String,
    pub format: Format,
    extended: bool,
    pub directory: bool,
    /// Atributo oculto de Windows o DOS. No filtra la extracción.
    pub hidden: bool,
    /// Destino literal de un enlace simbólico Unix.
    pub link: Option<String>,
    pub size: u64,
    pub packed: u64,
    pub method: u8,
    pub crc: Option<u32>,
    pub solid: bool,
    offset: u64,
    classic_header_len: u16,
    dictionary: usize,
    modified: Option<u32>,
}

fn take_bytes<'a>(src: &mut &'a [u8], count: u64) -> io::Result<&'a [u8]> {
    if count > src.len() as u64 {
        return Err(invalid("Campo fuera de los límites de la cabecera"));
    }
    let (data, rest) = src.split_at(count as usize);
    *src = rest;
    Ok(data)
}

fn parse_entry(mut fields: &[u8], mut extra: &[u8], packed: u64, offset: u64) -> io::Result<Entry> {
    let flags = vint(&mut fields)?;
    if flags & 8 != 0 {
        return Err(unsupported("tamaño original desconocido"));
    }
    let directory = flags & 1 != 0;
    let size = vint(&mut fields)?;
    let attributes = vint(&mut fields)?;
    let mut modified = (flags & 2 != 0).then(|| u32le(&mut fields)).transpose()?;
    let crc = (flags & 4 != 0).then(|| u32le(&mut fields)).transpose()?;
    let info = vint(&mut fields)?;
    let host = vint(&mut fields)?;
    let length = vint(&mut fields)?;
    let name = std::str::from_utf8(take_bytes(&mut fields, length)?)
        .map_err(|_| invalid("Nombre de archivo con UTF-8 incorrecto"))?
        .to_owned();
    let mut link = None;
    if host == 1 && !matches!(attributes & 0o170000, 0 | 0o040000 | 0o100000 | 0o120000) {
        return Err(unsupported("dispositivo Unix"));
    }
    while !extra.is_empty() {
        let len = vint(&mut extra)?;
        let mut record = take_bytes(&mut extra, len)?;
        match vint(&mut record)? {
            1 => return Err(unsupported("archivo con contraseña")),
            3 => {
                let times = vint(&mut record)?;
                if times & 3 == 3 {
                    modified = Some(u32le(&mut record)?);
                }
            }
            5 => {
                if record.is_empty() || vint(&mut record)? != 1 {
                    return Err(unsupported(
                        "redirección distinta de un enlace simbólico Unix",
                    ));
                }
                if link.is_some() || directory || packed != 0 || crc.is_some_and(|v| v != 0) {
                    return Err(invalid("Enlace duplicado o con datos adjuntos"));
                }
                if vint(&mut record)? & !1 != 0 {
                    return Err(unsupported("atributos de enlace desconocidos"));
                }
                let n = vint(&mut record)?;
                if size != 0 && size != n {
                    return Err(invalid("La longitud declarada del enlace es incorrecta"));
                }
                let target = std::str::from_utf8(take_bytes(&mut record, n)?)
                    .map_err(|_| invalid("Destino de enlace sin UTF-8"))?;
                if !record.is_empty() {
                    return Err(invalid("Sobran datos en la redirección"));
                }
                link = Some(target.to_owned());
            }
            _ => {}
        }
    }
    let method = ((info >> 7) & 7) as u8;
    let power = (info >> 10) & 31;
    if host == 1 && attributes & 0o170000 == 0o120000 && link.is_none() {
        return Err(invalid("Enlace sin destino"));
    }
    if link.is_some() && method != 0 {
        return Err(invalid("Enlace con método de compresión no válido"));
    }
    let version = info & 0x3f;
    if method > 5
        || version > 1
        || (version == 0 && (power > 15 || info >> 15 != 0))
        || power > 23
        || info >> 21 != 0
    {
        return Err(unsupported("parámetros desconocidos de compresión RAR"));
    }
    let fraction = if version == 1 { (info >> 15) & 31 } else { 0 };
    let dictionary = (32 + fraction) << (power + 12);
    if method != 0 && dictionary > decoder::MAX_WINDOW {
        return Err(unsupported("diccionario mayor de 8 GiB"));
    }
    let format = if version == 1 {
        Format::Rar7
    } else {
        Format::Rar5
    };
    let extended = version == 1 && info & 0x100000 == 0;
    if directory && (size != 0 || packed != 0) {
        return Err(invalid("La entrada de carpeta incluye datos"));
    }
    if method == 0 && link.is_none() && size != packed {
        return Err(invalid("Tamaños incompatibles en entrada sin compresión"));
    }
    Ok(Entry {
        name,
        hidden: host == 0 && attributes & 2 != 0,
        format,
        extended,
        directory,
        link,
        size,
        packed,
        method,
        crc,
        offset,
        classic_header_len: 0,
        modified,
        dictionary: usize::try_from(dictionary)
            .map_err(|_| unsupported("diccionario incompatible con el equipo"))?,
        solid: info & 64 != 0,
    })
}

struct Archive {
    src: BufReader<File>,
    entries: Vec<Entry>,
    summary: Summary,
}

impl Archive {
    fn open(path: &Path, progress: &mut Progress<'_>) -> io::Result<Self> {
        let file = File::open(path).map_err(|e| context(&path.display().to_string(), e))?;
        let size = file.metadata()?.len();
        let mut src = BufReader::new(file);
        let mut magic = [0; 8];
        src.read_exact(&mut magic)?;
        if magic.starts_with(b"Rar!\x1a\x07\x00") {
            src.seek(SeekFrom::Start(7))?;
            return legacy::open(src, size, progress);
        }
        if &magic != MAGIC {
            return Err(invalid("Falta la firma RAR"));
        }
        let mut names = Names::default();
        let mut entries = Vec::new();
        let mut summary = Summary {
            archive: size,
            ..Summary::default()
        };
        let mut main = false;
        loop {
            let header = read_header(&mut src)?;
            let mut buf = &header[..];
            let kind = vint(&mut buf)?;
            let flags = vint(&mut buf)?;
            if flags & 24 != 0 {
                return Err(unsupported("archivo dividido en volúmenes"));
            }
            let extra = if flags & 1 != 0 { vint(&mut buf)? } else { 0 };
            let packed = if flags & 2 != 0 { vint(&mut buf)? } else { 0 };
            if extra > buf.len() as u64 {
                return Err(invalid("Área de datos extra truncada"));
            }
            let (mut fields, extra) = buf.split_at(buf.len() - extra as usize);
            let offset = src.stream_position()?;
            if packed > size.saturating_sub(offset) {
                return Err(invalid("Datos truncados en el archivo RAR"));
            }
            match kind {
                4 => return Err(unsupported("cabeceras cifradas")),
                1 if !main => {
                    main = true;
                    if vint(&mut fields)? & 3 != 0 {
                        return Err(unsupported("archivo de varios volúmenes"));
                    }
                }
                _ if !main || kind == 1 => return Err(invalid("Cabecera principal incorrecta")),
                2 => {
                    let entry = parse_entry(fields, extra, packed, offset)?;
                    entry.register(&mut names, &mut summary)?;
                    progress.scan(&entry.name);
                    entries.push(entry);
                }
                3 => {} // Servicios (comentarios, recuperación, acceso rápido).
                5 => {
                    if vint(&mut fields)? & 1 != 0 {
                        return Err(unsupported("faltan volúmenes"));
                    }
                    break;
                }
                _ if flags & 4 != 0 => {}
                _ => return Err(unsupported("tipo de cabecera desconocido")),
            }
            if packed != 0 {
                src.seek(SeekFrom::Start(offset + packed))?;
            }
        }
        Ok(Self {
            src,
            entries,
            summary,
        })
    }

    fn process(
        mut self,
        root: Option<&Path>,
        plan: Plan,
        threads: usize,
        progress: &mut Progress<'_>,
    ) -> io::Result<Summary> {
        progress.begin(self.summary.original, self.summary.files);
        let (mut index, mut completed) = (0, 0);
        let mut ppm = ppm::Reader::open(&mut self, &plan.needed)?;
        let mut decoder = Decoders::default();
        let threads = if self
            .entries
            .iter()
            .zip(&plan.needed)
            .any(|(e, &needed)| needed && e.solid)
        {
            1
        } else {
            threads
        };
        // Crear todas las carpetas antes de cualquier enlace. Ningún archivo
        // ni directorio del RAR se escribe atravesando un enlace restaurado.
        for (i, entry) in self.entries.iter().enumerate() {
            if !plan.needed[i] {
                continue;
            }
            let selected = plan.selected[i];
            let regular = !entry.directory && entry.link.is_none();
            if regular && selected {
                index += 1;
                progress.file(&entry.name, index, completed);
            }
            let result = (|| {
                // El historial sólido va al sumidero, nunca al disco ni a
                // los contadores de elementos extraídos.
                let mut silent = Progress::default();
                let progress = if selected {
                    &mut *progress
                } else {
                    &mut silent
                };
                let mut file = None;
                if selected
                    && let Some(root) = root
                    && entry.link.is_none()
                {
                    paths::ensure_parents(root, &entry.name, entry.directory)?;
                    if !entry.directory {
                        file = Some(paths::new_file(&root.join(&entry.name))?);
                    }
                }
                if entry.directory {
                    return Ok(());
                }
                if let Some(reader) = &mut ppm {
                    // En el flujo clásico los enlaces también ocupan bytes.
                    match &mut file {
                        Some(dst) => reader.unpack(entry, dst, progress)?,
                        None => reader.unpack(entry, &mut io::sink(), progress)?,
                    }
                } else if entry.link.is_none() {
                    entry.unpack(
                        &mut self.src,
                        &mut decoder,
                        file.as_mut(),
                        threads,
                        progress,
                    )?;
                }
                if let (Some(file), Some(time)) = (file, entry.modified) {
                    file.set_modified(UNIX_EPOCH + Duration::from_secs(time.into()))?;
                }
                Ok(())
            })();
            result.map_err(|e| context(&entry.name, e))?;
            if regular && selected {
                completed += entry.size;
            }
        }
        if let Some(reader) = ppm {
            reader.finish()?;
            self.summary.system_reader = true;
        }
        // Validar el destino una sola vez, justo al restaurar el enlace.
        // Así el aviso y la creación reflejan exactamente la misma decisión.
        for (entry, &selected) in self.entries.iter().zip(&plan.selected) {
            let Some(target) = &entry.link else { continue };
            if !selected || !self.summary.record_link(&entry.name, target) {
                continue;
            }
            #[cfg(unix)]
            if let Some(root) = root {
                paths::ensure_parents(root, &entry.name, false)
                    .and_then(|()| std::os::unix::fs::symlink(target, root.join(&entry.name)))
                    .map_err(|e| context(&entry.name, e))?;
            }
        }
        progress.finish();
        Ok(self.summary)
    }
}

struct Checked<'a, 'p> {
    dst: &'a mut dyn Write,
    count: u64,
    crc: Crc,
    progress: Option<&'a mut Progress<'p>>,
}

impl Write for Checked<'_, '_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.dst.write(buf)?;
        self.count += n as u64;
        self.crc.update(&buf[..n]);
        if let Some(progress) = &mut self.progress {
            progress.advance(self.count);
        }
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.dst.flush()
    }
}

#[derive(Default)]
struct Decoders {
    current: Decoder,
    classic: LegacyDecoder,
}

impl Entry {
    fn register(&self, names: &mut Names, summary: &mut Summary) -> io::Result<()> {
        names.add(&self.name)?;
        if let Some(target) = &self.link {
            names.account_target(target)?;
        }
        self.count(summary)
    }

    fn count(&self, summary: &mut Summary) -> io::Result<()> {
        if self.directory {
            summary.directories += 1;
        } else if self.link.is_none() {
            summary.files += 1;
            summary.original = summary
                .original
                .checked_add(self.size)
                .ok_or_else(|| invalid("Tamaño total fuera de rango"))?;
            summary.without_crc += u64::from(self.crc.is_none());
        }

        Ok(())
    }

    fn unpack(
        &self,
        src: &mut BufReader<File>,
        decoder: &mut Decoders,
        mut file: Option<&mut File>,
        threads: usize,
        progress: &mut Progress<'_>,
    ) -> io::Result<()> {
        let mut sink = io::sink();
        let mut attempt = |count, retry| {
            let dst: &mut dyn Write = match file.as_deref_mut() {
                Some(f) => {
                    if retry {
                        f.rewind()?;
                    }
                    f
                }
                None => &mut sink,
            };
            self.unpack_to(src, decoder, dst, count, progress)
        };
        if threads > 1
            && self.format != Format::Classic
            && !self.solid
            && self.method == 3
            && self.dictionary == crate::encoder::BLOCK
            && self.size > crate::encoder::BLOCK as u64
        {
            // Los RAR externos pueden usar bloques dependientes. Descartar
            // el intento y repetir secuencialmente si necesitan el historial.
            return match attempt(threads, false) {
                Err(e) if e.kind() == io::ErrorKind::Unsupported => attempt(1, true),
                result => result,
            };
        }
        attempt(1, false)
    }

    fn unpack_to(
        &self,
        src: &mut BufReader<File>,
        decoder: &mut Decoders,
        dst: &mut dyn Write,
        threads: usize,
        progress: &mut Progress<'_>,
    ) -> io::Result<()> {
        src.seek(SeekFrom::Start(self.offset))?;
        let mut limited = src.take(self.packed);
        let mut checked = Checked {
            dst,
            count: 0,
            crc: Crc::default(),
            progress: Some(progress),
        };
        if self.method == 0 {
            io::copy(&mut limited, &mut checked)?;
        } else if self.format == Format::Classic {
            decoder.classic.decode(
                &mut limited,
                &mut checked,
                self.size,
                self.dictionary,
                self.solid,
            )?;
        } else if threads > 1 {
            decoder::independent(
                &mut limited,
                &mut checked,
                self.size,
                self.extended,
                threads,
            )?;
        } else {
            decoder.current.decode(
                &mut limited,
                &mut checked,
                self.size,
                self.dictionary,
                self.solid,
                self.extended,
            )?;
        }
        checked.flush()?;
        if limited.limit() != 0 || checked.count != self.size {
            return Err(invalid("Tamaño incorrecto al descomprimir"));
        }
        if self.crc.is_some_and(|expected| expected != checked.crc.0) {
            return Err(invalid("CRC32 incorrecto. Los datos están dañados"));
        }
        Ok(())
    }
}

/// Lee el índice y comprueba las cabeceras sin descomprimir los datos.
pub fn list(path: &Path) -> io::Result<Vec<Entry>> {
    Ok(Archive::open(path, &mut Progress::default())?.entries)
}

/// Comprueba que todos los ficheros tengan CRC32 y que los datos coincidan.
pub fn test(path: &Path) -> io::Result<Summary> {
    test_with(path, 0)
}

pub fn test_with(path: &Path, threads: usize) -> io::Result<Summary> {
    test_progress(path, threads, &mut Progress::default())
}

/// Verifica el archivo y comunica el progreso en bytes descomprimidos.
pub fn test_progress(
    path: &Path,
    threads: usize,
    progress: &mut Progress<'_>,
) -> io::Result<Summary> {
    let archive = Archive::open(path, progress)?;
    if archive.summary.without_crc != 0 {
        return Err(unsupported(
            "verificación sin CRC32. Hay datos cuya integridad no se puede comprobar. Se pueden extraer con un aviso",
        ));
    }
    let plan = Plan::all(archive.entries.len());
    archive.process(None, plan, parallel::threads(threads)?, progress)
}

/// Extrae en una carpeta nueva si el total declarado no supera el máximo.
pub fn extract(path: &Path, dest: &Path, limit: u64) -> io::Result<Summary> {
    extract_with(path, dest, limit, 0)
}

pub fn extract_with(path: &Path, dest: &Path, limit: u64, threads: usize) -> io::Result<Summary> {
    extract_progress(path, dest, limit, threads, &mut Progress::default())
}

/// Extrae en una carpeta nueva y comunica el progreso de los archivos normales.
pub fn extract_progress(
    path: &Path,
    dest: &Path,
    limit: u64,
    threads: usize,
    progress: &mut Progress<'_>,
) -> io::Result<Summary> {
    extract_selected_progress(path, dest, limit, threads, Selection::All, progress)
}

/// Valida el índice completo, pero solo escribe las entradas elegidas.
pub fn extract_selected_progress(
    path: &Path,
    dest: &Path,
    limit: u64,
    threads: usize,
    selection: Selection<'_>,
    progress: &mut Progress<'_>,
) -> io::Result<Summary> {
    let threads = parallel::threads(threads)?;
    let mut archive = if matches!(selection, Selection::All) {
        Archive::open(path, progress)?
    } else {
        progress.scan("");
        Archive::open(path, &mut Progress::default())?
    };
    let plan = Plan::new(&archive.entries, &mut archive.summary, selection, limit)?;
    paths::new_dir(dest).map_err(|e| paths::destination_error(dest, e))?;
    let result = archive.process(Some(dest), plan, threads, progress);
    if result.is_err() {
        let _ = fs::remove_dir_all(dest);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compressed(info: u64) -> io::Result<Entry> {
        let mut header = vec![0, 100, 0];
        crate::format::put(&mut header, info | (3 << 7));
        header.extend([1, 1, b'a']);
        parse_entry(&header, &[], 50, 0)
    }

    #[test]
    fn modern_link_with_declared_target_length() {
        let record = [7, 5, 1, 0, 3, b'a', b'b', b'c'];
        let link = |len, packed| parse_entry(&[0, len, 0, 1, 1, 1, b'x'], &record, packed, 0);
        for len in [0, 3] {
            assert_eq!(link(len, 0).unwrap().link.as_deref(), Some("abc"));
        }
        assert!(link(2, 0).is_err());
        assert!(link(3, 3).is_err());
    }

    #[test]
    fn rar7_dictionary_and_compatibility_flag() {
        let flags = 1 | (1 << 10) | (16 << 15);
        let native = compressed(flags).unwrap();
        assert_eq!(native.format, Format::Rar7);
        assert_eq!(native.dictionary, 384 * 1024);
        assert!(native.extended);
        let compatible = compressed(flags | (1 << 20)).unwrap();
        assert!(!compatible.extended);
        assert_eq!(compatible.dictionary, native.dictionary);
        assert_eq!(
            compressed(1 | (16 << 10)).unwrap().dictionary as u64,
            decoder::MAX_WINDOW
        );
        for unsupported in [
            2,
            1 | (16 << 10) | (1 << 15),
            16 << 10,
            1 << 15,
            1 << 20,
            1 << 21,
        ] {
            assert_eq!(
                compressed(unsupported).unwrap_err().kind(),
                io::ErrorKind::Unsupported
            );
        }
    }
}
