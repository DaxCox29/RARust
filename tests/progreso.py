"""Comprueba los eventos de progreso de la CLI con datos temporales.

    python3 tests/progreso.py

Requiere el binario local de RARust ya compilado en modo release.
"""

import filecmp
import random
import subprocess
import tempfile
import unicodedata
from pathlib import Path

RARUST = Path(__file__).resolve().parents[1] / "target" / "release" / "rarust"
PREFIX = "RARUST\t"


def check(condition, detail):
    if not condition:
        raise AssertionError(detail)


def nfc(name):
    return unicodedata.normalize("NFC", name)


def invoke(root, operation, *args, progress=True, success=True):
    command = [RARUST, operation]
    if progress:
        command.append("--progress")
    result = subprocess.run(
        [*command, *args], cwd=root, stdin=subprocess.DEVNULL,
        capture_output=True, encoding="utf-8", timeout=120,
    )
    check((result.returncode == 0) == success, (operation, result.returncode, result.stderr))
    check(PREFIX not in result.stdout, f"{operation} mezcló el progreso con el resumen")
    if success:
        check(result.stdout.strip() and len(result.stdout.splitlines()) == 1,
              f"Resumen inesperado de {operation}: {result.stdout!r}")
    if not progress:
        check(not result.stderr, f"Salida inesperada sin --progress: {result.stderr!r}")
    return result


def events(result, *, success=True):
    """Mantener el campo vacío que sigue al último tabulador de «done»."""
    if success:
        check(result.stderr.endswith("\n"), "Falta la línea final completa en stderr")
    for line in result.stderr.split("\n"):
        if not line:
            continue
        if not success and not line.startswith(PREFIX):
            continue  # Diagnóstico de la operación fallida.
        fields = line.split("\t")
        check(len(fields) == 7 and fields[0] == "RARUST", f"Evento mal formado: {line!r}")
        stage, name = fields[1], fields[6]
        check(stage in ("scan", "work", "done"), f"Etapa desconocida: {stage}")
        check(all(field.isascii() and field.isdecimal() for field in fields[2:6]),
              f"Contador no válido: {line!r}")
        yield (stage, *map(int, fields[2:6]), nfc(name))


def validate(result, files):
    offsets = [0]
    for original in files:
        offsets.append(offsets[-1] + original.stat().st_size)
    total = offsets[-1]
    previous_bytes = previous_index = 0
    started = finished = False
    named = False
    for stage, done, expected, index, count, name in events(result):
        check(not finished, "Se emitieron eventos después de done")
        if stage == "scan":
            check(not started, "El escaneo llegó después de work")
            continue  # Durante el escaneo los totales aún pueden ser desconocidos.
        started = True
        check((expected, count) == (total, len(files)), (stage, expected, count, total, len(files)))
        check(previous_bytes <= done <= total, f"Bytes fuera de orden: {previous_bytes} → {done}")
        check(previous_index <= index <= count, f"Índice fuera de orden: {previous_index} → {index}")
        previous_bytes, previous_index = done, index
        if stage == "done":
            check((done, index, name) == (total, count, ""), "Indicadores finales incompletos")
            finished = True
        elif index:
            check(Path(name).name == nfc(files[index - 1].name),
                  f"Nombre incorrecto para el índice {index}: {name!r}")
            check(offsets[index - 1] <= done <= offsets[index],
                  f"Avance incompatible con el archivo {index}: {done}")
            named = True
        else:
            check(name == "", f"Nombre inesperado antes del primer archivo: {name!r}")
    check(finished, "No se recibió done")
    if total:
        check(named, "Falta el nombre del archivo durante work")


def round_trip(root, source, files, *, compare_plain=False):
    archive = root / "prueba.rar"
    destination = root / "extraída"
    for op, args in (("c", (archive, source)), ("t", (archive,)), ("x", (archive, destination))):
        result = invoke(root, op, *args)
        # El motor puede agrupar actualizaciones y saltar archivos muy rápidos.
        validate(result, files)
        if compare_plain:
            plain = {"c": (root / "normal.rar", source), "t": (archive,),
                     "x": (archive, root / "normal")}[op]
            summary = invoke(root, op, *plain, progress=False).stdout
            check(result.stdout == summary, f"--progress cambió el resumen de {op}")
    check((destination / source.name).exists(), "Falta la entrada principal")
    for original in files:
        output = destination / original.relative_to(root)
        check(filecmp.cmp(original, output, shallow=False), f"Contenido diferente: {original.name}")


def large(root):
    source = root / "registros de música 📦.bin"
    rng = random.Random(4287)
    with source.open("wb") as stream:
        for _ in range(512):
            stream.write(rng.randbytes(32768) * 2)
        stream.write(b"fin")
    round_trip(root, source, [source])


def mixed(root):
    folder = root / "varios"
    folder.mkdir()
    (folder / "vacía").mkdir()
    files = [folder / f"parte {i:03}.txt" for i in range(48)]
    for i, path in enumerate(files):
        path.write_bytes(b"prueba de progreso\n" * i)
    (folder / "enlace").symlink_to(files[-1].name)
    round_trip(root, folder, files, compare_plain=True)


def empty(root):
    source = root / "carpeta sin archivos"
    source.mkdir()
    round_trip(root, source, [])


def zero(root):
    source = root / "cero bytes.txt"
    source.touch()
    round_trip(root, source, [source])


def failures(root):
    # Un registro corto almacenado sin compresión permite dañar solo el contenido.
    data = b"registro-230714"
    source = root / "datos.txt"
    source.write_bytes(data)
    archive = root / "danado.rar"
    invoke(root, "c", archive, source, progress=False)
    raw = archive.read_bytes()
    check(raw.count(data) == 1, "No se localizó el dato de prueba")
    archive.write_bytes(raw.replace(data, b"X" + data[1:]))
    for op, args in (("c", (archive, source)), ("t", (archive,)), ("x", (archive, root / "salida"))):
        result = invoke(root, op, *args, success=False)
        check(not any(stage == "done" for stage, *_ in events(result, success=False)),
              f"{op} comunicó éxito pese al error")


if __name__ == "__main__":
    if not RARUST.is_file():
        raise SystemExit("Falta el ejecutable target/release/rarust")
    for test in (large, mixed, empty, zero, failures):
        with tempfile.TemporaryDirectory(prefix="rarust-progreso-") as folder:
            test(Path(folder))
    print("OK  Progreso de creación, verificación y extracción, vacíos y errores")
