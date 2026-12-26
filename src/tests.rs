use crate::crc::Crc;
use crate::format::{MAGIC, put, write_header};
use crate::{create, extract, list, test};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

struct Sandbox(PathBuf);

impl Sandbox {
    fn new() -> Self {
        static ID: AtomicU64 = AtomicU64::new(0);
        let id = ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rarust-{}-{id}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

// Cabeceras pequeñas con CRC correcto para probar la validación posterior.
fn sample(archive: &Path, files: &[&str], extra: &[u8], checksum: bool) {
    let mut bytes = MAGIC.to_vec();
    write_header(&mut bytes, &[1, 0, 0]).unwrap();
    for name in files {
        let mut header = vec![
            2,
            3,
            extra.len() as u8,
            1,
            if checksum { 4 } else { 0 },
            1,
            0,
        ];
        if checksum {
            header.extend(Crc::of(b"a").to_le_bytes());
        }
        header.extend([0, 1]);
        put(&mut header, name.len() as u64);
        header.extend_from_slice(name.as_bytes());
        header.extend_from_slice(extra);
        write_header(&mut bytes, &header).unwrap();
        bytes.push(b'a');
    }
    write_header(&mut bytes, &[5, 4, 0]).unwrap();
    fs::write(archive, bytes).unwrap();
}

#[test]
fn folders_and_mixed_methods() {
    let dir = Sandbox::new();
    let input = dir.path("datos");
    let archive = dir.path("datos.rar");
    let dest = dir.path("salida");
    fs::create_dir_all(input.join("vacía")).unwrap();
    let text = "Esto se repite en muchos bloques.\n".repeat(21_000);
    fs::write(input.join("notas.txt"), &text).unwrap();
    fs::write(input.join("cero"), []).unwrap();
    fs::write(input.join("breve"), b"rar").unwrap();
    let stats = create(&archive, &[input]).unwrap();
    assert_eq!((stats.files, stats.directories), (3, 2));
    assert!(stats.archive < stats.original / 10);
    let entries = list(&archive).unwrap();
    assert_eq!(entries.len(), 5);
    for entry in entries {
        if entry.name.ends_with("notas.txt") {
            assert_eq!(entry.method, 3);
            assert!(entry.packed < entry.size);
        } else {
            assert_eq!(entry.method, 0);
        }
    }
    test(&archive).unwrap();
    extract(&archive, &dest, stats.original).unwrap();
    assert_eq!(
        fs::read_to_string(dest.join("datos/notas.txt")).unwrap(),
        text
    );
    assert_eq!(fs::read(dest.join("datos/breve")).unwrap(), b"rar");
    assert!(dest.join("datos/vacía").is_dir());
    assert!(fs::read(dest.join("datos/cero")).unwrap().is_empty());
}

#[test]
fn incompressible_multiple_blocks_are_stored() {
    let dir = Sandbox::new();
    let mut seed = 0xace1_u32;
    let bytes: Vec<_> = (0..(crate::encoder::BLOCK + 1))
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as u8
        })
        .collect();
    let input = dir.path("datos");
    fs::write(&input, &bytes).unwrap();
    let archive = dir.path("ejemplo.rar");
    create(&archive, &[input]).unwrap();
    let entries = list(&archive).unwrap();
    assert_eq!(entries[0].method, 0);
    assert_eq!(entries[0].packed, bytes.len() as u64);
    extract(&archive, &dir.path("salida"), u64::MAX).unwrap();
    assert_eq!(bytes, fs::read(dir.path("salida/datos")).unwrap());
}

#[test]
fn no_overwrite_or_excess_output() {
    let dir = Sandbox::new();
    let archive = dir.path("datos.rar");
    sample(&archive, &["a.txt", "b.txt"], &[], true);
    let before = fs::read(&archive).unwrap();
    assert_eq!(
        create(&archive, std::slice::from_ref(&archive))
            .unwrap_err()
            .kind(),
        ErrorKind::AlreadyExists
    );
    assert_eq!(before, fs::read(&archive).unwrap());
    let dest = dir.path("salida");
    assert!(extract(&archive, &dest, 1).is_err());
    assert!(!dest.exists());
    fs::create_dir(&dest).unwrap();
    fs::write(dest.join("a.txt"), "original").unwrap();
    assert_eq!(
        extract(&archive, &dest, 2).unwrap_err().kind(),
        ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"original");
    assert!(!dest.join("b.txt").exists());
}

#[test]
fn rejects_unsafe_or_duplicate_paths() {
    let dir = Sandbox::new();
    let archive = dir.path("paths.rar");
    let dest = dir.path("out");
    for name in [
        "../otra",
        "/absoluto",
        "a/../../otra",
        "a//b",
        "a/./b",
        "a/..",
        "C:/data",
        "a\\b",
        "nul\0",
        "a\nb",
        "",
        "ORIGINAL",
    ] {
        sample(&archive, &["original", name], &[], true);
        assert!(extract(&archive, &dest, 100).is_err(), "{name:?}");
        assert!(!dest.exists());
    }
    assert!(!dir.path("otra").exists());
}

#[test]
fn damaged_content_is_never_reported_as_verified() {
    let dir = Sandbox::new();
    let archive = dir.path("sample.rar");
    let dest = dir.path("out");
    sample(&archive, &["first", "second"], &[], true);
    let good = fs::read(&archive).unwrap();
    for cut in 0..good.len() {
        fs::write(&archive, &good[..cut]).unwrap();
        assert!(test(&archive).is_err());
    }
    for at in [9, good.len() - 9] {
        let mut corrupt = good.clone();
        corrupt[at] ^= 1;
        fs::write(&archive, corrupt).unwrap();
        assert!(test(&archive).is_err());
        assert!(extract(&archive, &dest, 100).is_err());
        assert!(!dest.exists());
    }
    sample(&archive, &["unknown"], &[], false);
    assert!(test(&archive).is_err());
    assert_eq!(extract(&archive, &dest, 100).unwrap().without_crc, 1);
}

#[test]
fn rejects_redirects_encryption_and_split_archives() {
    let dir = Sandbox::new();
    let archive = dir.path("unsupported.rar");
    for kind in [1, 5] {
        sample(&archive, &["unsafe"], &[1, kind], true);
        assert_eq!(list(&archive).unwrap_err().kind(), ErrorKind::Unsupported);
    }
    for header in [[1, 0, 1], [4, 0, 0]] {
        let mut bytes = MAGIC.to_vec();
        write_header(&mut bytes, &header).unwrap();
        fs::write(&archive, bytes).unwrap();
        assert_eq!(list(&archive).unwrap_err().kind(), ErrorKind::Unsupported);
    }
}

#[cfg(unix)]
#[test]
fn refuse_input_symlinks() {
    let dir = Sandbox::new();
    let link = dir.path("enlace");
    let folder = dir.path("real");
    fs::create_dir(&folder).unwrap();
    std::os::unix::fs::symlink(&folder, &link).unwrap();
    let archive = dir.path("enlace.rar");
    for path in ["enlace", "enlace/", "enlace/."] {
        assert_eq!(
            create(&archive, &[dir.path(path)]).unwrap_err().kind(),
            ErrorKind::Unsupported
        );
        assert!(!archive.exists());
    }
}

#[cfg(unix)]
#[test]
fn internal_links_and_external_metadata() {
    use std::os::unix::fs::symlink;
    let dir = Sandbox::new();
    let root = dir.path("backup");
    let modules = root.join("app/.next/dev/node_modules");
    let target = root.join("app/node_modules/better-sqlite3");
    fs::create_dir_all(&modules).unwrap();
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("index.js"), b"archivo").unwrap();
    let relative = "../../../node_modules/better-sqlite3";
    let external = dir.path("externo");
    fs::write(&external, b"no incluir contenido externo").unwrap();
    symlink(relative, modules.join("sqlite")).unwrap();
    symlink(".", root.join("ciclo")).unwrap();
    symlink(&external, root.join("absoluto")).unwrap();
    symlink("../../externo", root.join("fuera")).unwrap();
    symlink("ciclo/../../externo", root.join("ambiguo")).unwrap();

    let rar = dir.path("prueba.rar");
    let result = create(&rar, &[root]).unwrap();
    assert_eq!(result.files, 1);
    assert_eq!(result.original, 7);
    assert_eq!((result.links, result.blocked_links), (5, 3));
    assert_eq!(test(&rar).unwrap().links, 5);
    assert!(
        list(&rar)
            .unwrap()
            .iter()
            .any(|e| { e.name == "backup/absoluto" && e.link.as_deref() == external.to_str() })
    );
    let out = dir.path("out");
    let restored = extract(&rar, &out, 7).unwrap();
    assert_eq!((restored.links, restored.blocked_links), (5, 3));
    let base = out.join("backup");
    let alias = base.join("app/.next/dev/node_modules/sqlite");
    assert_eq!(fs::read_link(&alias).unwrap(), Path::new(relative));
    assert_eq!(fs::read(alias.join("index.js")).unwrap(), b"archivo");
    assert_eq!(fs::read_link(base.join("ciclo")).unwrap(), Path::new("."));
    for name in ["absoluto", "fuera", "ambiguo"] {
        assert_eq!(
            fs::symlink_metadata(base.join(name)).unwrap_err().kind(),
            ErrorKind::NotFound
        );
    }
}

#[cfg(unix)]
#[test]
fn a_link_cannot_be_used_as_an_output_directory() {
    let dir = Sandbox::new();
    let archive = dir.path("enlaces.rar");
    let mut bytes = MAGIC.to_vec();
    write_header(&mut bytes, &[1, 0, 0]).unwrap();
    // Dos enlaces. El segundo intenta usar el primero como carpeta.
    for path in ["alias", "alias/redireccion"] {
        let mut header = vec![2, 3, 6, 0, 0, 0, 0, 0, 1, path.len() as u8];
        header.extend_from_slice(path.as_bytes());
        header.extend([5, 5, 1, 0, 1, b'.']);
        write_header(&mut bytes, &header).unwrap();
    }
    write_header(&mut bytes, &[5, 4, 0]).unwrap();
    fs::write(&archive, bytes).unwrap();
    let out = dir.path("out");
    assert!(extract(&archive, &out, 0).is_err());
    assert!(!out.exists());
}

#[cfg(target_os = "macos")]
#[test]
fn selective_python_link_restoration() {
    use crate::{Progress, Selection, extract_selected_progress};
    use std::os::unix::fs::symlink;
    let dir = Sandbox::new();
    let venv = dir.path("venv");
    let bin = venv.join("bin");
    let target = "/usr/bin/python3";
    fs::create_dir_all(&bin).unwrap();
    symlink(target, bin.join("python3")).unwrap();
    let archive = dir.path("python.rar");
    let summary = create(&archive, std::slice::from_ref(&venv)).unwrap();
    assert_eq!((summary.links, summary.blocked_links), (1, 0));
    let out = dir.path("all");
    let report = extract(&archive, &out, 0).unwrap();
    assert_eq!(report.blocked_links, 0);
    assert_eq!(
        fs::read_link(out.join("venv/bin/python3")).unwrap(),
        Path::new(target)
    );
    symlink(target, bin.join("otro")).unwrap();
    let second = dir.path("mixed.rar");
    assert_eq!(create(&second, &[venv]).unwrap().blocked_links, 1);
    let partial = dir.path("solo");
    let report = extract_selected_progress(
        &second,
        &partial,
        0,
        1,
        Selection::Exact(&["venv/bin/python3".into()]),
        &mut Progress::default(),
    )
    .unwrap();
    assert_eq!((report.links, report.blocked_links), (1, 0));
    assert!(report.first_blocked.is_none());
    assert!(partial.join("venv/bin/python3").is_symlink());
    assert!(!partial.join("venv/bin/otro").is_symlink());
    for path in [
        "/tmp/python3",
        "/usr/bin/../bin/python3",
        "/usr/bin/python3/",
        "/usr/bin/sh",
        "/etc/passwd",
    ] {
        assert!(!crate::paths::restorable_link("venv/bin/python3", path));
    }
}

#[test]
fn same_archive_with_one_or_many_workers() {
    use crate::{Format, create_with, extract_with, test_with};
    let sandbox = Sandbox::new();
    let root = sandbox.path("datos");
    fs::create_dir_all(root.join("vacía")).unwrap();
    for id in 0..12 {
        fs::write(root.join(id.to_string()), vec![id; 2048]).unwrap();
    }
    let n = 4 * crate::encoder::BLOCK + 13;
    let data: Vec<u8> = (0..n).map(|i| ((i >> 11) ^ (i * 7)) as u8).collect();
    fs::write(root.join("grande"), &data).unwrap();
    for format in [Format::Classic, Format::Rar5, Format::Rar7] {
        let single = sandbox.path(&format!("{format:?}-1.rar"));
        let multi = sandbox.path(&format!("{format:?}-4.rar"));
        let dest = sandbox.path(&format!("{format:?}"));
        let inputs = std::slice::from_ref(&root);
        create_with(&single, inputs, format, 1).unwrap();
        let stats = create_with(&multi, inputs, format, 4).unwrap();
        assert_eq!(fs::read(single).unwrap(), fs::read(&multi).unwrap());
        assert_eq!((stats.files, stats.directories), (13, 2));
        let entries = list(&multi).unwrap();
        assert!(entries.iter().all(|entry| entry.format == format));
        assert!(
            entries
                .iter()
                .any(|entry| entry.size == n as u64 && entry.method == 3)
        );
        assert!(!test_with(&multi, 1).unwrap().system_reader);
        assert!(!test_with(&multi, 4).unwrap().system_reader);
        extract_with(&multi, &dest, stats.original, 4).unwrap();
        assert_eq!(fs::read(dest.join("datos/grande")).unwrap(), data);
        assert!(dest.join("datos/vacía").is_dir());
        for id in 0..12 {
            assert_eq!(
                fs::read(dest.join("datos").join(id.to_string())).unwrap(),
                vec![id; 2048]
            );
        }
    }
    let bad = sandbox.path("hilos.rar");
    assert!(create_with(&bad, &[root], Format::Rar7, 33).is_err());
    assert!(!bad.exists());
}

#[test]
fn classic_crc_and_truncation() {
    let sandbox = Sandbox::new();
    let input = sandbox.path("á");
    let archive = sandbox.path("clásico.rar");
    let dest = sandbox.path("out");
    fs::write(&input, b"datos").unwrap();
    crate::create_with(&archive, &[input], crate::Format::Classic, 2).unwrap();
    let data = fs::read(&archive).unwrap();
    assert_eq!(list(&archive).unwrap()[0].method, 0);
    for at in [10, 23, data.len() - 8, data.len() - 1] {
        let mut damaged = data.clone();
        damaged[at] ^= 1;
        fs::write(&archive, &damaged).unwrap();
        assert!(test(&archive).is_err());
        assert!(extract(&archive, &dest, 16).is_err());
        assert!(!dest.exists());
    }
    for end in 0..data.len() {
        fs::write(&archive, &data[..end]).unwrap();
        assert!(test(&archive).is_err());
    }
}

#[test]
fn modern_irregular_blocks_fall_back_to_sequential_decoding() {
    let sandbox = Sandbox::new();
    let archive = sandbox.path("irregular.rar");
    let dest = sandbox.path("out");
    let block = crate::encoder::BLOCK;
    let chunks = [vec![1; block], vec![2; block - 17], vec![3; 100]];
    let data = chunks.concat();
    let mut encoded = vec![];
    for (i, chunk) in chunks.iter().enumerate() {
        encoded.extend(crate::encoder::encode(chunk, i == 2, true));
    }
    let mut header = vec![2, 2];
    put(&mut header, encoded.len() as u64);
    header.push(4);
    put(&mut header, data.len() as u64);
    header.push(0);
    header.extend(Crc::of(&data).to_le_bytes());
    put(&mut header, 1 | (3 << 7) | (1 << 10));
    header.extend([1, 1, b'x']);
    let mut bytes = MAGIC.to_vec();
    write_header(&mut bytes, &[1, 0, 0]).unwrap();
    write_header(&mut bytes, &header).unwrap();
    bytes.extend(encoded);
    write_header(&mut bytes, &[5, 4, 0]).unwrap();
    fs::write(&archive, bytes).unwrap();
    crate::extract_with(&archive, &dest, data.len() as u64, 3).unwrap();
    assert_eq!(fs::read(dest.join("x")).unwrap(), data);
}
