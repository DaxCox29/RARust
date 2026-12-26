"""Extracción selectiva en un directorio temporal. Uso: python3 tests/seleccion.py ruta/a/rarust"""

import subprocess
import sys
import tempfile
import zlib
from pathlib import Path


def run(*args, selection="", success=True):
    result = subprocess.run([RARUST, *args], input=selection, capture_output=True,
                            encoding="utf-8", timeout=30)
    if result.returncode < 0 or (result.returncode == 0) != success:
        raise AssertionError((args, result.returncode, result.stderr))
    return result


def check_tree(root, source, *paths):
    expected = set(paths)
    for name in paths:
        expected.update(str(p) for p in Path(name).parents if p != Path("."))
    actual = {p.relative_to(root).as_posix() for p in root.rglob("*")}
    if actual != expected:
        raise AssertionError((root, actual, expected))
    for name in paths:
        original, extracted = source / name, root / name
        if original.is_dir():
            if not extracted.is_dir():
                raise AssertionError(name)
        elif extracted.read_bytes() != original.read_bytes():
            raise AssertionError(name)


def check_progress(result, source, names):
    total = sum((source / name).stat().st_size for name in names)
    last = None
    reported = set()
    for line in result.stderr.splitlines():
        if not line.startswith("RARUST\t") or line.startswith("RARUST\tscan\t"):
            continue
        _, stage, done, size, index, count, name = line.split("\t")
        if (int(size), int(count)) != (total, len(names)):
            raise AssertionError(line)
        if stage == "work" and name:
            reported.add(name)
        last = stage, int(done), int(index)
    if reported != set(names) or last != ("done", total, len(names)):
        raise AssertionError(result.stderr)


def test_format(tmp, version):
    folder = "backup/datos"
    first = folder + "/informe de 東京 📦.txt"
    hidden = folder + "/.config/clave"
    empty = "backup/sin archivos"
    second = "backup/datos copia/informe de 東京 📦.txt"
    large = "backup/00-grande.bin"
    for name, content in [(first, b"uno" * 9000), (second, b"dos"), (hidden, b"oculto"),
                          (large, b"G" * (1024 * 1024 + 1))]:
        (tmp / name).parent.mkdir(parents=True, exist_ok=True)
        (tmp / name).write_bytes(content)
    (tmp / empty).mkdir()
    archive = tmp / "backup.rar"
    run("c", "--format", version, archive, tmp / "backup")
    run("t", archive)

    rejected = tmp / "rechazado"

    def reject(*flags, selection="", limit=()):
        run("x", *flags, archive, rejected, *limit, selection=selection, success=False)
        if rejected.exists():
            raise AssertionError(f"Quedó un destino tras el error de {flags}")

    reject("--selection-stdin")
    reject("--selection-stdin", selection=f"{first}\nbackup/inexistente\n")
    reject("--include", "")
    reject("--include", folder, "--include", "backup/inexistente")
    reject("--include", large, limit=("1",))

    # En las cabeceras de ficheros regulares creadas por RARust el nombre
    # termina justo donde empieza el flujo comprimido. Dañar solo ese flujo.
    raw = bytearray(archive.read_bytes())
    path = (large.replace("/", "\\") if version in ("3", "4") else large).encode()
    raw[raw.index(path) + len(path) + 1] ^= 0xFF
    archive.write_bytes(raw)
    run("t", archive, success=False)
    reject("--include", large)

    single = tmp / "individual"
    run("x", "--include", first, archive, single)
    check_tree(single, tmp, first)

    # La selección exacta de la interfaz permite excluir un hijo de la carpeta.
    exact = tmp / "exacta"
    result = run("x", "--selection-stdin", "--progress", archive, exact, "1",
                 selection=f"{second}\n{folder}\n{first}\n{empty}\n")
    check_tree(exact, tmp, first, second, empty)
    check_progress(result, tmp, [first, second])

    # La variante recursiva incluye los ocultos y excluye «datos copia».
    recursive = tmp / "recursiva"
    run("x", "--include", folder, "--include", empty, archive, recursive, "1")
    check_tree(recursive, tmp, first, hidden, empty)


def test_implicit_folder(tmp):
    # Dos ficheros RAR 5 sin cabeceras de directorio, con prefijos similares.
    def crc(data):
        return zlib.crc32(data).to_bytes(4, "little")

    def header(fields):
        body = bytes([len(fields)]) + fields
        return crc(body) + body

    archive = tmp / "implicitas.rar"
    data = b"Rar!\x1a\x07\x01\0" + header(bytes([1, 0, 0]))
    for name in (b"a/b", b"ab/c"):
        fields = bytes([2, 2, 1, 4, 1, 0]) + crc(b"x") + bytes([0, 1, len(name)])
        data += header(fields + name) + b"x"
    archive.write_bytes(data + header(bytes([5, 4, 0])))
    out = tmp / "salida"
    run("x", "--include", "a", archive, out)
    if (out / "a/b").read_bytes() != b"x" or (out / "ab").exists():
        raise AssertionError("Selección incorrecta de una carpeta implícita")


if __name__ == "__main__":
    RARUST = Path(sys.argv[1]).resolve()
    for version in ("3", "4", "5", "7"):
        with tempfile.TemporaryDirectory() as tmp:
            test_format(Path(tmp), version)
    with tempfile.TemporaryDirectory() as tmp:
        test_implicit_folder(Path(tmp))
    print("OK  Extracción selectiva, progreso, límites y datos omitidos en RAR 3, 4, 5 y 7")
