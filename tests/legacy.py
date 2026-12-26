"""Comprueba los formatos clásicos con el binario de release y con bsdtar.

    python3 tests/legacy.py
    python3 tests/legacy.py --extensa [carpeta_con_muestras_clásicas_de_confianza]
"""

import argparse
import os
import random
import tempfile
from pathlib import Path

from enlaces import RARUST, run, tree
from interop import contents, extensive_sources, verify


def basic(tmp, version):
    source = tmp / "original"
    folder = source / "proyecto"
    (folder / "vacía").mkdir(parents=True)
    (folder / "vacío").touch()
    (folder / "página 📦.txt").write_bytes("hola, señor\n".encode() * 60_000)
    (folder / "ruido.bin").write_bytes(random.Random(204).randbytes(300_000))
    if os.name == "posix":
        (folder / "atajo").symlink_to("página 📦.txt")

    archive = tmp / f"serie-{version}.rar"
    run(RARUST, "c", "--format", version, archive, folder)
    with archive.open("rb") as file:
        if file.read(7) != b"Rar!\x1a\x07\0":
            raise AssertionError("Firma RAR clásica incorrecta")
    files = {}
    for line in run(RARUST, "l", archive).splitlines():
        kind, size, packed, name = line.split("\t")
        if kind == "archivo" and int(size):
            files[Path(name).suffix] = int(packed) < int(size)
    if files != {".txt": True, ".bin": False}:
        raise AssertionError("No se eligió el método esperado para cada archivo")

    run(RARUST, "t", archive)
    expected = tree(source)
    out = tmp / "rarust"
    run(RARUST, "x", archive, out)
    if tree(out) != expected:
        raise AssertionError("Los datos restaurados por RARust no coinciden")
    reference = tmp / "bsdtar"
    reference.mkdir()
    run("bsdtar", "-xf", archive, "-C", reference)
    if tree(reference, external=True) != expected:
        raise AssertionError("Los datos restaurados por bsdtar no coinciden")
    print(f"OK  --format {version} · {len(expected)} entradas")


def extensive(tmp):
    source = tmp / "original"
    (source / "vacio").mkdir(parents=True)
    for name, data in extensive_sources():
        path = source / name
        path.parent.mkdir(exist_ok=True, parents=True)
        path.write_bytes(data)
    archive = tmp / "clasico.rar"
    run(RARUST, "c", "--format", "4", archive, *sorted(source.iterdir()))
    verify(archive, contents(source))


def samples(folder):
    archives = sorted(folder.glob("*.rar"))
    if not archives:
        raise ValueError("No se encontraron muestras en la carpeta indicada")
    for archive in archives:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            run(RARUST, "l", archive)
            summary = run(RARUST, "t", archive)
            run(RARUST, "x", archive, root / "salida")
            print(f"OK  {archive.name} · {summary.strip()}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--extensa", action="store_true", help="Incluye 418 archivos adicionales")
    parser.add_argument("muestras", nargs="?", type=Path,
                        help="Carpeta opcional de archivos RAR 3/4 de confianza")
    args = parser.parse_args()
    for version in ("3", "4"):
        with tempfile.TemporaryDirectory() as tmp:
            basic(Path(tmp), version)
    if args.extensa:
        with tempfile.TemporaryDirectory() as tmp:
            extensive(Path(tmp))
    if args.muestras:
        samples(args.muestras)
