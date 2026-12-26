"""Datos sintéticos reproducibles para medir velocidad y tamaño de archivo.

* texto (32 MiB) contiene accesos HTTP y eventos JSON por línea, 16 MiB cada uno.
* binario (32 MiB) mezcla bloques de 64 B a 8 KiB nuevos, repetidos y modificados.
* ruido (32 MiB) contiene bytes pseudoaleatorios de baja compresibilidad.
* pequenos (8 MiB) reparte 512 registros de 16 KiB en 16 carpetas para medir
  también el coste por archivo.

Usa Python 3.9 o posterior. Las semillas son independientes para cada conjunto.
"""

from collections import deque
from pathlib import Path
from random import Random


MIB = 1024 * 1024
SERVICES = ("pedidos", "pagos", "catalogo", "perfiles", "mensajes", "envios")
STATUS = (200, 200, 200, 200, 201, 204, 304, 400, 401, 404, 429, 503)


def _log(path: Path, size: int, seed: int, *, jsonl: bool = False) -> None:
    rng = Random(seed)
    data = bytearray()
    row = 0
    while True:
        second = row // 10
        stamp = f"2025-03-16T{second // 3600:02}:{second // 60 % 60:02}:{second % 60:02}.{row % 10}Z"
        service = rng.choice(SERVICES)
        status = rng.choice(STATUS)
        user = rng.randrange(10_000)
        elapsed = rng.randrange(500)
        if jsonl:
            line = (
                f'{{"time":"{stamp}","service":"{service}","user":{user},'
                f'"request":"{rng.getrandbits(64):016x}","status":{status},"ms":{elapsed}}}'
            )
        else:
            method = rng.choice(("GET", "GET", "GET", "POST", "PUT"))
            line = (
                f'192.0.2.{rng.randrange(1, 255)} - - [{stamp}] '
                f'"{method} /api/v1/{service}/{user} HTTP/1.1" '
                f'{status} {rng.randrange(16_384)} {elapsed}ms'
            )
        record = line.encode("ascii") + b"\n"
        if len(data) + len(record) > size:
            # Completar la última línea sin truncar un registro.
            data[-1:] = b" " * (size - len(data)) + b"\n"
            path.write_bytes(data)
            return
        data.extend(record)
        row += 1


def _binary(path: Path) -> None:
    rng = Random(2202)
    recent = deque(maxlen=64)
    data = bytearray()
    while len(data) < 32 * MIB:
        if not recent or rng.randrange(10) < 4:
            block = rng.randbytes(64 << rng.randrange(8))
        else:
            block = rng.choice(recent)
            if rng.randrange(3) == 0:
                at = rng.randrange(len(block) - 15)
                block = block[:at] + rng.randbytes(16) + block[at + 16:]
        recent.append(block)
        data.extend(block)
    path.write_bytes(memoryview(data)[:32 * MIB])


def generate(root: Path) -> dict[str, Path]:
    """Crea cuatro carpetas nuevas bajo root y devuelve sus rutas por nombre."""
    paths = {name: root / name for name in ("texto", "binario", "ruido", "pequenos")}
    for folder in paths.values():
        folder.mkdir(parents=True)
    _log(paths["texto"] / "accesos.log", 16 * MIB, 1101)
    _log(paths["texto"] / "eventos.jsonl", 16 * MIB, 1102, jsonl=True)
    _binary(paths["binario"] / "bloques.bin")
    (paths["ruido"] / "ruido.bin").write_bytes(Random(3303).randbytes(32 * MIB))
    for group in range(16):
        folder = paths["pequenos"] / f"equipo-{group:02}"
        folder.mkdir()
        for index in range(32):
            _log(folder / f"servicio-{index:02}.log", 16 * 1024, 4404 + group * 32 + index)
    return paths
