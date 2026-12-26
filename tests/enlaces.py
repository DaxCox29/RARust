"""Prueba de enlaces relativos internos en Unix. Ejecutar tras cargo build --release."""

import os
import random
import subprocess
import tempfile
import unicodedata
from pathlib import Path


RARUST = Path(__file__).resolve().parents[1] / "target" / "release" / "rarust"


def run(*args):
    return subprocess.run(
        args, check=True, stdout=subprocess.PIPE, encoding="utf-8", timeout=30
    ).stdout


def nfc(value):
    return unicodedata.normalize("NFC", value)


def tree(root, *, external=False):
    """Inspecciona los enlaces antes de comprobar si son carpetas o archivos."""
    entries = {}

    def visit(folder):
        for path in folder.iterdir():
            name = nfc(path.relative_to(root).as_posix())
            if name in entries:
                raise AssertionError(f"Ruta duplicada: {name}")
            if path.is_symlink():
                target = os.readlink(path)
                # En macOS bsdtar puede descomponer los acentos en Unicode.
                entries[name] = ("enlace", nfc(target) if external else target)
            elif path.is_dir():
                entries[name] = ("carpeta", None)
                visit(path)
            elif path.is_file():
                entries[name] = ("archivo", path.read_bytes())
            else:
                raise AssertionError(f"Entrada inesperada: {name}")

    visit(root)
    return entries


def test_links(tmp):
    original = tmp / "original"
    account = original / "backup" / "cuentas"
    modules = account / ".next" / "dev" / "node_modules"
    package = account / "node_modules" / "better-sqlite3"
    modules.mkdir(parents=True)
    package.mkdir(parents=True)
    rng = random.Random(2026)
    (package / "index.node").write_bytes(rng.randbytes(128 * 1024))
    (package / "catálogo.bin").write_bytes(rng.randbytes(128 * 1024))
    (modules / "better-sqlite3-90e2652d1716b047").symlink_to(
        "../../../node_modules/better-sqlite3", target_is_directory=True
    )
    (account / "último catálogo.bin").symlink_to("node_modules/better-sqlite3/catálogo.bin")
    expected = tree(original)
    archive = tmp / "backup.rar"
    run(RARUST, "c", archive, original / "backup")

    # Cada archivo contiene 128 KiB de ruido. Duplicar uno excedería este margen.
    if archive.stat().st_size > 320 * 1024:
        raise AssertionError("El tamaño del RAR sugiere datos duplicados")
    listing = {}
    for line in run(RARUST, "l", archive).splitlines():
        kind, _, _, name = line.split("\t")
        name = nfc(name)
        if name in listing:
            raise AssertionError(f"Entrada duplicada en el índice: {name}")
        listing[name] = kind
    if listing != {name: kind for name, (kind, _) in expected.items()}:
        raise AssertionError(f"Rutas o tipos incorrectos en el índice: {listing}")
    run(RARUST, "t", archive)

    ours = tmp / "rarust"
    run(RARUST, "x", archive, ours)
    if tree(ours) != expected:
        raise AssertionError("RARust no restauró los archivos y enlaces originales")
    reference = tmp / "bsdtar"
    reference.mkdir()
    run("bsdtar", "-xf", archive, "-C", reference)
    if tree(reference, external=True) != expected:
        raise AssertionError("bsdtar no restauró los archivos y enlaces originales")
    print("OK  RARust y bsdtar preservaron ambos enlaces relativos sin duplicar datos")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as folder:
        test_links(Path(folder))
