//! Lectura complementaria de ficheros clásicos con PPMd mediante libarchive.
//! El proceso solo recibe la entrada por descriptor y envía bytes por stdout.
//! RARust conserva el control de rutas, límites, archivos, enlaces y CRC.
use super::*;
use std::process::{Child, Command, Stdio};
use std::thread::{self, JoinHandle};

pub(super) struct Reader {
    child: Child,
    writer: Option<JoinHandle<io::Result<()>>>,
}

// bsdtar interpreta los nombres de argv como patrones. En vez de pasarle
// rutas del usuario, se envían solo los bloques ya validados del índice,
// con sus cabeceras originales y sin descomprimir sus datos en este hilo.
fn stream_selected(
    mut src: impl Read + Seek,
    mut dst: impl Write,
    blocks: &[(u64, u64)],
) -> io::Result<()> {
    crate::legacy_write::begin(&mut dst)?;
    for &(offset, len) in blocks {
        src.seek(SeekFrom::Start(offset))?;
        if io::copy(&mut src.by_ref().take(len), &mut dst)? != len {
            return Err(invalid("Datos truncados en el archivo RAR 3/4"));
        }
    }
    crate::legacy_write::end(&mut dst)
}

impl Reader {
    pub(super) fn open(archive: &mut Archive, needed: &[bool]) -> io::Result<Option<Self>> {
        for (entry, &include) in archive.entries.iter().zip(needed) {
            if !include
                || entry.format != Format::Classic
                || entry.solid
                || entry.method == 0
                || entry.packed == 0
            {
                continue;
            }
            archive.src.seek(SeekFrom::Start(entry.offset))?;
            let mut first = [0];
            archive.src.read_exact(&mut first)?;
            if first[0] & 128 == 0 {
                continue;
            }
            let partial = needed.contains(&false);
            let input = if partial {
                Stdio::piped()
            } else {
                archive.src.rewind()?;
                Stdio::from(archive.src.get_ref().try_clone()?)
            };
            let child = Command::new("/usr/bin/bsdtar")
                .args(["-xOf", "-"])
                .env_clear()
                .env("LANG", "en_US.UTF-8")
                .stdin(input)
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| context("PPMd de RAR 3/4 requiere /usr/bin/bsdtar", e))?;
            let mut reader = Self {
                child,
                writer: None,
            };
            if partial {
                let mut blocks = Vec::new();
                for (entry, &include) in archive.entries.iter().zip(needed) {
                    if include && !entry.directory {
                        let header = u64::from(entry.classic_header_len);
                        blocks.push((entry.offset - header, header + entry.packed));
                    }
                }
                // El hilo principal debe drenar stdout mientras se llena stdin.
                let src = archive.src.get_ref().try_clone()?;
                let input = reader.child.stdin.take().unwrap();
                reader.writer = Some(
                    thread::Builder::new().spawn(move || stream_selected(src, input, &blocks))?,
                );
            }
            return Ok(Some(reader));
        }
        Ok(None)
    }

    pub(super) fn unpack(
        &mut self,
        entry: &Entry,
        dst: &mut dyn Write,
        progress: &mut Progress<'_>,
    ) -> io::Result<()> {
        let mut checked = Checked {
            dst,
            count: 0,
            crc: Crc::default(),
            progress: entry.link.is_none().then_some(progress),
        };
        io::copy(
            &mut self.child.stdout.as_mut().unwrap().take(entry.size),
            &mut checked,
        )?;
        checked.flush()?;
        // bsdtar rellena con ceros los enlaces al escribir en stdout. El
        // lector de cabeceras ya comprobó el CRC de su destino literal.
        if checked.count != entry.size || (entry.link.is_none() && Some(checked.crc.0) != entry.crc)
        {
            return Err(invalid(
                "Tamaño o CRC32 incorrecto al leer RAR 3/4 con PPMd",
            ));
        }
        Ok(())
    }

    pub(super) fn finish(mut self) -> io::Result<()> {
        if self.child.stdout.as_mut().unwrap().read(&mut [0])? != 0 || !self.child.wait()?.success()
        {
            return Err(invalid(
                "No se pudo completar la lectura de RAR 3/4 con PPMd",
            ));
        }
        if let Some(writer) = self.writer.take() {
            writer
                .join()
                .map_err(|_| invalid("No se pudo completar la lectura de RAR 3/4 con PPMd"))??;
        }
        Ok(())
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        // Cerrar el lector de stdin antes de esperar al escritor bloqueado.
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

#[test]
fn selective_stream_copies_only_requested_blocks_and_rejects_truncation() {
    let src = io::Cursor::new(b"aXXXbbXXXc");
    let mut stream = Vec::new();
    stream_selected(src.clone(), &mut stream, &[(4, 2), (9, 1)]).unwrap();
    let mut expected = Vec::new();
    crate::legacy_write::begin(&mut expected).unwrap();
    expected.extend_from_slice(b"bbc");
    crate::legacy_write::end(&mut expected).unwrap();
    assert_eq!(stream, expected);
    assert!(stream_selected(src, io::sink(), &[(9, 2)]).is_err());
}
