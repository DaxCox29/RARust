"""Compara RARust con bsdtar en carpetas temporales. No requiere red.

    cargo build --release
    python3 tests/interop.py [carpeta_con_muestras_rar5]

Muestras externas de libarchive (2d3a853910193791ca11e71784542603e17f4924)
    libarchive/test/test_read_format_rar5_<nombre>.rar.uu
    arm, compressed, fileattr, multiple_files, multiple_files_solid, owner,
    solid, stored, stored_manyfiles, win32.
Decodifica los archivos .uu con uudecode en una carpeta aparte para usarlos.
"""

import argparse
import hashlib
import random
import shutil
import subprocess
import tempfile
import unicodedata
from pathlib import Path


RARUST = Path(__file__).resolve().parents[1] / "target" / "release" / "rarust"


def run(*args):
    subprocess.run(args, check=True, stdout=subprocess.DEVNULL, timeout=60)


def contents(root):
    """Compara también las carpetas vacías. Ignora permisos y fechas."""
    if not root.is_dir():
        raise AssertionError(f"Falta la carpeta {root}")
    tree = {}
    for path in root.rglob("*"):
        # APFS y bsdtar pueden devolver distinta composición de los acentos.
        name = Path(unicodedata.normalize("NFC", str(path.relative_to(root))))
        if name in tree:
            raise AssertionError(f"Nombre Unicode ambiguo en {root}: {name}")
        if path.is_symlink() or not (path.is_dir() or path.is_file()):
            raise ValueError(f"Entrada especial inesperada en la prueba: {name}")
        tree[name] = None
        if path.is_file():
            digest = hashlib.sha256()
            with path.open("rb") as file:
                for chunk in iter(lambda: file.read(65536), b""):
                    digest.update(chunk)
            tree[name] = digest.digest()
    return tree


def compare(root, expected):
    actual = contents(root)
    if actual.keys() != expected.keys():
        raise AssertionError(f"Rutas distintas en {root}: {actual.keys() ^ expected.keys()}")
    for path in expected:
        if actual[path] != expected[path]:
            raise AssertionError(f"Contenido distinto en {root / path}")


def verify(archive, expected=None):
    with tempfile.TemporaryDirectory() as tmp:
        ours = Path(tmp) / "rarust"
        reference = Path(tmp) / "bsdtar"
        run(RARUST, "l", archive)
        run(RARUST, "t", archive)
        run(RARUST, "x", archive, ours)
        reference.mkdir()
        run(
            "bsdtar", "-xf", archive, "-C", reference,
            "--no-same-owner", "--no-same-permissions", "--no-acls",
            "--no-xattrs", "--no-fflags",
        )
        if expected is None:
            expected = contents(reference)
        else:
            compare(reference, expected)
        compare(ours, expected)
        if archive.name in ("solid.rar", "multiple_files_solid.rar"):
            # El último archivo puede depender de los anteriores. Solo deben
            # aparecer ese archivo y sus directorios en el destino.
            listing = subprocess.check_output([RARUST, "l", archive], encoding="utf-8")
            last = [line.split("\t")[3] for line in listing.splitlines() if line.startswith("archivo\t")][-1]
            selected = Path(tmp) / "parcial"
            run(RARUST, "x", "--include", last, archive, selected)
            path = Path(unicodedata.normalize("NFC", last))
            subset = {ancestor: None for ancestor in path.parents if ancestor != Path(".")}
            subset[path] = expected[path]
            compare(selected, subset)
            print(f"OK  {archive.name} · extracción selectiva sólida")
        print(f"OK  {archive.name} · {len(expected)} entradas")


def extensive_sources():
    """Datos sintéticos para los límites de tamaños, tablas y distancias."""
    rng = random.Random(49189983124)
    block = 256 * 1024
    sizes = {2**n + j for n in range(22) for j in (-1, 0, 1)}
    sizes.update(range(23, 34))
    sizes.update((62, 63, 254, 258, 4098, 4099, block+7, block+127, block+257, block+4097))
    for size in sorted(sizes):
        yield f"size/zero.{size}", bytes(size)
        yield f"size/random.{size}", rng.randbytes(size)
        period = rng.randbytes(max(1, size // 3))
        yield f"size/period.{size}", (period * 8)[:size]
    distances = {2**i + j for i in range(1, 19) for j in (-1, 0, 1)
                 if 0 < 2**i + j <= block - 5}
    distances.update((block-128, block-16, block-1024, 98305, 196608))
    for distance in sorted(distances):
        period = rng.randbytes(distance)
        yield f"dist/d{distance}", period + period[:min(distance, block-distance)] + bytes(block)
    for n in [2, 3, 4, 7, 8, 9, 16, 30, 32, 64, 110, 124, 127, 128, 129, 161, 178,
              222, 246, 251, 252, 253, 254, 255, 256]:
        yield f"alphabet/{n}", bytes(rng.choices(range(n), k=block+500))
    for tail in [1, 2, 3, 4, 5, 7, 8, 9, 11, 13, 15, 17, 31, 65, 256, 998, 65534]:
        yield f"last/{tail}", bytes(block) + rng.randbytes(tail)
    yield "big/pattern", bytes([255, 0, 127, 128]) * block * 25
    yield "big/mixed", b"".join(rng.randbytes(block) + bytes(block) for _ in range(20))
    yield "big/noise", rng.randbytes(block * 22 + 1)
    yield "text/poesía ♥.ñ", ("canción ràpida entre nubes y žluťoučký kůň 🎉\n" * 1000).encode()
    yield "many/" + "m" * 247 + ".bin", b"B" * 32767
    yield "many/" + "/".join(["ma"] * 60 + ["fin"]), b"Terminal" * 222
    for i in range(75):
        size = rng.randint(4, 65536)
        yield f"mix/random{i}", b"".join(
            rng.randbytes(rng.randint(1, 90)) * rng.randint(1, 20)
            for _ in range(1 + size // 450)
        )


def extensive():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp) / "original"
        (root / "vacio").mkdir(parents=True)
        for name, value in extensive_sources():
            path = root / name
            path.parent.mkdir(exist_ok=True, parents=True)
            path.write_bytes(value)
        archive = Path(tmp) / "extensa.rar"
        run(RARUST, "c", archive, *sorted(root.iterdir()))
        verify(archive, contents(root))
        original_size = sum(p.stat().st_size for p in root.rglob("*") if p.is_file())
        print(f"    {original_size} → {archive.stat().st_size} bytes")


def round_trip():
    with tempfile.TemporaryDirectory() as tmp:
        source = Path(tmp) / "original"
        subdir = source / "proyecto" / "datos de prueba"
        (subdir / "vacía").mkdir(parents=True)
        (source / "leeme.txt").write_text("RARust\n", encoding="utf-8")
        (subdir / "vacío").touch()
        random_bytes = random.Random(42).randbytes(262_149)
        (subdir / "ruido.bin").write_bytes(random_bytes)
        (subdir / "secuencia.bin").write_bytes(bytes(range(256)) * 1025)
        (subdir / "notas 📦.txt").write_bytes("rápido y sencillo\n".encode() * 120_000)
        (subdir / "distancias.bin").write_bytes(
            b"".join(random_bytes[:n] * 3 for n in (35, 257, 8_193, 70_001, 131_071))
        )
        archive = Path(tmp) / "prueba.rar"
        expected = contents(source)
        run(RARUST, "c", archive, *sorted(source.iterdir()))
        original_size = sum(p.stat().st_size for p in source.rglob("*") if p.is_file())
        if archive.stat().st_size >= original_size:
            raise AssertionError("El corpus repetitivo no se ha comprimido")
        with archive.open("rb") as file:
            if file.read(8) != b"Rar!\x1a\x07\x01\x00":
                raise AssertionError("Falta la firma RAR 5")
        verify(archive, expected)
        print(f"    {original_size} → {archive.stat().st_size} bytes")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument(
        "muestras", nargs="?", type=Path,
        help="Carpeta opcional con muestras .rar de confianza y compatibles",
    )
    parser.add_argument("--extensa", action="store_true",
                        help="Genera y compara 418 archivos adicionales en una carpeta temporal")
    args = parser.parse_args()
    if not shutil.which("bsdtar"):
        parser.error("Se necesita bsdtar con soporte para RAR 5")
    if not RARUST.is_file():
        parser.error("Compila primero con cargo build --release")
    round_trip()
    if args.extensa:
        extensive()
    if args.muestras:
        archives = sorted(args.muestras.glob("*.rar"))
        if not archives:
            parser.error("Sin muestras .rar en esa carpeta")
        for sample in archives:
            verify(sample.resolve())
