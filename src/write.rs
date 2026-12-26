use crate::crc::Crc;
use crate::encoder::{self, BLOCK};
use crate::format::{MAGIC, put, write_header};
use crate::paths::{self, Names};
use crate::{Format, Progress, Summary, context, invalid, legacy_write, parallel, unsupported};
use std::collections::HashSet;
use std::fs::{self, File, Metadata};
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub(crate) struct Source {
    path: PathBuf,
    pub(crate) name: String,
    pub(crate) metadata: Metadata,
    pub(crate) link: Option<String>,
    links_directory: bool,
}

fn collect(
    path: &Path,
    parent: &str,
    names: &mut Names,
    files: &mut Vec<Source>,
    progress: &mut Progress<'_>,
) -> io::Result<()> {
    let at_path = |e| context(&path.display().to_string(), e);
    let metadata = fs::symlink_metadata(path).map_err(at_path)?;
    let link = if metadata.is_symlink() {
        if parent.is_empty() {
            return Err(at_path(unsupported(
                "selecciona la carpeta que contiene el enlace simbólico",
            )));
        }
        let target = fs::read_link(path)
            .map_err(at_path)?
            .into_os_string()
            .into_string()
            .map_err(|_| at_path(invalid("Destino de enlace sin UTF-8")))?;
        names.account_target(&target).map_err(at_path)?;
        Some(target)
    } else if metadata.is_file() || metadata.is_dir() {
        None
    } else {
        return Err(at_path(unsupported(
            "archivo especial que no es un fichero normal",
        )));
    };
    let basename = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| at_path(invalid("Se requiere un nombre de archivo o carpeta UTF-8")))?;
    let name = if parent.is_empty() {
        basename.to_owned()
    } else {
        format!("{parent}/{basename}")
    };
    names.add(&name)?;
    progress.scan(&name);
    let dir = metadata.is_dir();
    files.push(Source {
        path: path.to_owned(),
        name: name.clone(),
        metadata,
        link,
        links_directory: false,
    });
    if dir {
        let mut children = fs::read_dir(path)
            .map_err(at_path)?
            .map(|r| r.map(|e| e.path()))
            .collect::<io::Result<Vec<_>>>()
            .map_err(at_path)?;
        children.sort();
        for child in children {
            collect(&child, &name, names, files, progress)?;
        }
    }
    Ok(())
}

impl Format {
    fn encode_block(self, bytes: &[u8], last: bool) -> Vec<u8> {
        match self {
            Self::Classic => legacy_write::encode(bytes, last),
            Self::Rar5 | Self::Rar7 => encoder::encode(bytes, last, self == Self::Rar7),
        }
    }
}

impl Source {
    pub(crate) fn size(&self) -> u64 {
        if self.metadata.is_dir() || self.link.is_some() {
            0
        } else {
            self.metadata.len()
        }
    }

    pub(crate) fn mode(&self) -> u32 {
        if self.link.is_some() {
            0o120777
        } else if self.metadata.is_dir() {
            0o40755
        } else {
            0o100644
        }
    }

    pub(crate) fn modified_seconds(&self) -> Option<u64> {
        self.metadata
            .modified()
            .ok()?
            .duration_since(UNIX_EPOCH)
            .ok()
            .map(|t| t.as_secs())
    }

    fn header(
        &self,
        dst: &mut impl Write,
        packed: u64,
        crc: u32,
        format: Format,
    ) -> io::Result<()> {
        if format == Format::Classic {
            return legacy_write::file_header(dst, self, packed, crc);
        }
        let dir = self.metadata.is_dir();
        let size = self.size();
        let compressed = packed < size;
        let mtime = self.modified_seconds().and_then(|s| u32::try_from(s).ok());
        let mut b = vec![2, 2]; // Cabecera de archivo con área de datos
        let mut extra = Vec::new();
        if let Some(target) = &self.link {
            // Redirección RAR 5 (tipo 5), enlace simbólico Unix (subtipo 1).
            let mut record = vec![5, 1, u8::from(self.links_directory)];
            put(&mut record, target.len() as u64);
            record.extend_from_slice(target.as_bytes());
            put(&mut extra, record.len() as u64);
            extra.extend_from_slice(&record);
            b[1] |= 1;
            put(&mut b, extra.len() as u64);
        }
        let packed_offset = b.len();
        // Reservar el espacio de un vint del tamaño original permite rellenar
        // después la cabecera sin mover los datos de un archivo grande.
        put(&mut b, packed);
        let width = 1 + size.max(1).ilog2() as usize / 7;
        while b.len() < packed_offset + width {
            *b.last_mut().unwrap() |= 128;
            b.push(0);
        }
        b.push(if dir { 1 } else { 4 } | (u8::from(mtime.is_some()) << 1));
        put(&mut b, size);
        put(&mut b, u64::from(self.mode()));
        if let Some(t) = mtime {
            b.extend_from_slice(&t.to_le_bytes());
        }
        if !dir {
            b.extend_from_slice(&crc.to_le_bytes());
        }
        // Método 3 o 0, diccionario de 256 KiB y algoritmo de versión 0 o 1.
        put(
            &mut b,
            u64::from(format == Format::Rar7) | (1 << 10) | if compressed { 3 << 7 } else { 0 },
        );
        b.push(1); // Unix
        put(&mut b, self.name.len() as u64);
        b.extend_from_slice(self.name.as_bytes());
        b.extend_from_slice(&extra);
        write_header(dst, &b)
    }

    fn append(
        &self,
        dst: &mut (impl Write + Seek),
        threads: usize,
        format: Format,
        mut advance: impl FnMut(u64),
    ) -> io::Result<()> {
        let size = self.size();
        if self.metadata.is_dir() || self.link.is_some() {
            return self.header(dst, 0, 0, format);
        }
        let mut src = File::open(&self.path)?;
        if size <= BLOCK as u64 {
            let mut buf = vec![0; size as usize];
            let bytes = &mut buf[..];
            src.read_exact(bytes)?;
            if src.read(&mut [0])? != 0 {
                return Err(invalid("Cambió el tamaño durante la lectura"));
            }
            // Para una entrada pequeña se conoce toda la cabecera antes de escribir.
            let compressed = (size >= 24).then(|| format.encode_block(bytes, true));
            let body = compressed
                .as_deref()
                .filter(|b| b.len() < bytes.len())
                .unwrap_or(bytes);
            self.header(dst, body.len() as u64, Crc::of(bytes), format)?;
            return dst.write_all(body);
        }

        let start = dst.stream_position()?;
        self.header(dst, size, 0, format)?;
        let data = dst.stream_position()?;
        let mut crc = Crc::default();
        let count = size.div_ceil(BLOCK as u64);
        let mut packed = 0;
        let mut processed = 0;
        parallel::ordered(
            count,
            threads,
            |index| {
                let left = size - index * BLOCK as u64;
                let mut chunk = vec![0; left.min(BLOCK as u64) as usize];
                src.read_exact(&mut chunk)?;
                crc.update(&chunk);
                Ok((chunk, index + 1 == count))
            },
            |(bytes, last)| Ok(format.encode_block(&bytes, last)),
            |block| {
                dst.write_all(&block)?;
                packed += block.len() as u64;
                processed = (processed + BLOCK as u64).min(size);
                advance(processed);
                Ok(())
            },
        )?;
        if src.read(&mut [0])? != 0 {
            return Err(invalid("Cambió el tamaño durante la lectura"));
        }
        if packed >= size {
            // Los bloques no ahorran espacio. Reutilizar el área de datos y
            // comprobar la segunda lectura sin volver a contar los bytes.
            src.rewind()?;
            dst.seek(SeekFrom::Start(data))?;
            let mut check = Crc::default();
            let mut buffer = vec![0; BLOCK];
            let mut left = size;
            while left > 0 {
                let n = left.min(BLOCK as u64) as usize;
                src.read_exact(&mut buffer[..n])?;
                check.update(&buffer[..n]);
                dst.write_all(&buffer[..n])?;
                left -= n as u64;
            }
            if crc.0 != check.0 || src.read(&mut [0])? != 0 {
                return Err(invalid("El archivo cambió durante la compresión"));
            }
            packed = size;
        }
        dst.seek(SeekFrom::Start(start))?;
        self.header(dst, packed, crc.0, format)?;
        debug_assert_eq!(dst.stream_position()?, data);
        dst.seek(SeekFrom::Start(data + packed))?;
        Ok(())
    }
}

/// Crea un archivo no sólido nuevo. No sustituye un destino existente.
pub fn create(archive: &Path, inputs: &[PathBuf]) -> io::Result<Summary> {
    create_with(archive, inputs, Format::Rar5, 0)
}

/// El valor 0 selecciona automáticamente los hilos disponibles.
pub fn create_with(
    archive: &Path,
    inputs: &[PathBuf],
    format: Format,
    threads: usize,
) -> io::Result<Summary> {
    create_progress(archive, inputs, format, threads, &mut Progress::default())
}

/// Crea el archivo y comunica el avance en orden desde el hilo que llama.
pub fn create_progress(
    archive: &Path,
    inputs: &[PathBuf],
    format: Format,
    threads: usize,
    progress: &mut Progress<'_>,
) -> io::Result<Summary> {
    let threads = parallel::threads(threads)?;
    if inputs.is_empty() {
        return Err(invalid("Elige al menos un archivo o carpeta"));
    }
    let mut sources = Vec::new();
    let mut names = Names::default();
    for path in inputs {
        let path = if path == Path::new(".") {
            std::env::current_dir()?
        } else {
            // Un separador final hace que symlink_metadata siga un enlace
            // de carpeta en Unix. Reconstruir la ruta sin ese separador.
            path.components().collect()
        };
        collect(&path, "", &mut names, &mut sources, progress)?;
    }
    let mut stats = Summary::default();
    for file in &sources {
        if let Some(target) = &file.link {
            stats.record_link(&file.name, target);
        } else if file.metadata.is_dir() {
            stats.directories += 1;
        } else {
            stats.files += 1;
            stats.original = stats
                .original
                .checked_add(file.size())
                .ok_or_else(|| invalid("Tamaño total fuera de rango"))?;
        }
    }
    progress.begin(stats.original, stats.files);
    // Consultar solo el índice. No hacer stat de la ruta a la que apunta el enlace.
    if stats.links > 0 {
        let directories: HashSet<_> = sources
            .iter()
            .filter(|s| s.metadata.is_dir())
            .map(|s| s.name.clone())
            .collect();
        for source in &mut sources {
            if let Some(target) = &source.link {
                source.links_directory = paths::target_name(&source.name, target)
                    .is_some_and(|name| directories.contains(&name));
            }
        }
    }
    let output = paths::new_file(archive).map_err(|e| paths::destination_error(archive, e))?;
    stats.archive =
        write_archive(output, &sources, threads, format, progress).inspect_err(|_| {
            let _ = fs::remove_file(archive);
        })?;
    progress.finish();
    Ok(stats)
}

fn write_archive(
    output: File,
    files: &[Source],
    threads: usize,
    format: Format,
    progress: &mut Progress<'_>,
) -> io::Result<u64> {
    let mut dst = BufWriter::new(output);
    if format == Format::Classic {
        legacy_write::begin(&mut dst)?;
    } else {
        dst.write_all(MAGIC)?;
        write_header(&mut dst, &[1, 0, 0])?;
    }
    let mut index = 0;
    let mut previous = 0;
    let mut begin_file = |file: &Source, progress: &mut Progress<'_>| {
        index += 1;
        progress.file(&file.name, index, previous);
        previous += file.size();
    };
    let mut rest = files;
    while let Some(first) = rest.first() {
        if first.size() > BLOCK as u64 {
            begin_file(first, progress);
            first
                .append(&mut dst, threads, format, |done| progress.advance(done))
                .map_err(|e| context(&first.name, e))?;
            rest = &rest[1..];
            continue;
        }
        let count = rest.iter().take_while(|f| f.size() <= BLOCK as u64).count();
        let (batch, tail) = rest.split_at(count);
        rest = tail;
        // Las entradas pequeñas caben en un solo bloque. Se pueden preparar
        // varias a la vez, sin retener en memoria el árbol completo de datos.
        parallel::ordered(
            count as u64,
            if count >= 4 { threads } else { 1 },
            |i| Ok(&batch[i as usize]),
            |file| {
                let mut bytes = io::Cursor::new(Vec::new());
                file.append(&mut bytes, 1, format, |_| {})
                    .map_err(|e| context(&file.name, e))?;
                Ok((file, bytes.into_inner()))
            },
            |(file, bytes)| {
                // Solo el coordinador informa del progreso, en orden de escritura.
                if file.metadata.is_file() {
                    begin_file(file, progress);
                    dst.write_all(&bytes)?;
                    progress.advance(file.size());
                    Ok(())
                } else {
                    dst.write_all(&bytes)
                }
            },
        )?;
    }
    if format == Format::Classic {
        legacy_write::end(&mut dst)?;
    } else {
        write_header(&mut dst, &[5, 4, 0])?;
    }
    dst.flush()?;
    let size = dst.stream_position()?;
    dst.get_ref().set_len(size)?;
    dst.get_ref().sync_all()?;
    Ok(size)
}
