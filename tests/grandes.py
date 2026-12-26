"""Mide compresión y extracción de ficheros sintéticos de 1, 2 y 3 GB en macOS.

Ejecuta desde el proyecto con Python 3.9+ y target/release/rarust actualizado.
Requiere RAR instalado por separado. Solo escribe datos temporales en target/
y resultados en benchmarks/grandes.{csv,json}. Reserva unos 20 GB libres.
"""

import argparse
import csv
import filecmp
import hashlib
import json
import platform
import re
import resource
import shutil
import struct
import subprocess
import tempfile
import time
from datetime import datetime, timedelta
from pathlib import Path
from random import Random

from corpus import MIB, SERVICES, STATUS

PROJECT = Path(__file__).resolve().parents[1]
RARUST = PROJECT / "target" / "release" / "rarust"
REPORTS = PROJECT / "benchmarks"
GB = 1_000_000_000
WARMUP = 10_000_000
ENGINES = ("rarust", "rarust1", "rar", "rar1")
INPUT = "datos.bin"


def generate(path, size, seed):
    """Escribe megabytes decimales completos, sin huecos ni bloques globales reciclados."""
    if size <= 0 or size % 1_000_000:
        raise ValueError("Se requieren MB decimales completos.")
    rng = Random(seed)
    # Precalcular campos comunes. Cada línea tendrá fecha y un identificador nuevo.
    templates = []
    for _ in range(16384):
        event = (f' 192.0.2.{rng.randrange(1,255)} "{rng.choice(("GET","GET","POST","PUT"))} '
                 f'/api/v1/{rng.choice(SERVICES)}/{rng.randrange(100000)} HTTP/1.1" '
                 f'{rng.choice(STATUS)} {rng.randrange(16384)} {rng.randrange(500)}ms')
        templates.append(event.encode("ascii").ljust(88) + b" id=")
    stamp = datetime(2025, 3, 16, rng.randrange(3))
    with path.open("xb", buffering=4 * MIB) as output:
        for _ in range(size // 1_000_000):
            # 3125 líneas de 128 bytes, 125 solicitudes por segundo.
            indices = struct.unpack("<3125H", rng.randbytes(6250))
            ids = rng.randbytes(3125 * 8).hex().encode("ascii")
            text = bytearray()
            for group in range(0, 3125, 125):
                prefix = stamp.isoformat().encode("ascii")
                stamp += timedelta(seconds=1)
                text.extend(b"".join(prefix + templates[indices[i] & 16383] +
                                    ids[16*i:16*i+16] + b"\n" for i in range(group, group+125)))
            output.write(text)
            # 300 kB nuevos y otros 300 kB de segmentos reordenados a poca distancia.
            for _ in range(6):
                blocks = [rng.randbytes(5000) for _ in range(10)]
                output.write(b"".join(blocks))
                rng.shuffle(blocks)
                output.write(b"".join(blocks))
    if path.stat().st_size != size:
        raise RuntimeError("Tamaño incorrecto de los datos sintéticos.")


def digest(path):
    sha = hashlib.sha256()
    with path.open("rb") as data:
        for chunk in iter(lambda: data.read(4 * MIB), b""):
            sha.update(chunk)
    return sha.hexdigest()


def command(engine, operation, archive, target, official):
    if engine in ("rar", "rar1"):
        options = ["-cfg-", "-idq"]
        if engine == "rar1":
            options.append("-mt1")
            if operation == "c":
                options.append("-md256k")
        if operation == "c":
            return [official, "a", "-m3", "-s-", *options, archive, target]
        return [official, "x", *options, archive, target + "/"]
    threads = "1" if engine == "rarust1" else "0"
    return [str(RARUST), operation, "--threads", threads, archive, target]


def run(root, case, official, engine, operation, source, repetition):
    archive = (engine if operation == "c" else source) + ".rar"
    target = INPUT if operation == "c" else "salida"
    args = command(engine, operation, archive, target, official)
    if operation == "c":
        (root / archive).unlink(missing_ok=True)
    row = dict(engine=engine, operation=operation, source=source, repetition=repetition,
               cross=operation == "x" and source != engine)
    try:
        before = resource.getrusage(resource.RUSAGE_CHILDREN)
        begin = time.perf_counter_ns()
        try:
            proc = subprocess.run(args, cwd=root, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                  stderr=subprocess.STDOUT)
        finally:
            end = time.perf_counter_ns()
            after = resource.getrusage(resource.RUSAGE_CHILDREN)
            user, system = after.ru_utime - before.ru_utime, after.ru_stime - before.ru_stime
            row.update(seconds=(end - begin) / 1e9, user_seconds=user, system_seconds=system,
                       cpu_seconds=user+system)
            case["runs"].append(row)
        if proc.returncode:
            details = proc.stdout.decode(errors="replace").strip()[-1000:]
            raise RuntimeError(f"Código {proc.returncode}. {details}")
        row["archive_bytes"] = (root / archive).stat().st_size
        if operation == "x":
            folder = root / target
            output = folder / INPUT
            if list(folder.iterdir()) != [output] or output.is_symlink() or not output.is_file():
                raise RuntimeError("Contenido inesperado al extraer.")
            row["sha256"] = digest(output)
            if row["sha256"] != case["sha256"]:
                raise RuntimeError("El SHA-256 de los datos extraídos es diferente.")
        print(f"  {engine:8} {operation} {source:8} {row['seconds']:8.3f} s · "
              f"{case['bytes']/MIB/row['seconds']:7.2f} MiB/s · CPU {row['cpu_seconds']:.3f} s",
              flush=True)
    except (OSError, RuntimeError) as error:
        row["error"] = str(error)
        if not row["cross"]:
            raise
        print(f"  Error cruzado {engine} sobre {source}: {error}", flush=True)
    finally:
        if operation == "x" and (root / target).is_dir():
            shutil.rmtree(root / target)


def save(data):
    REPORTS.mkdir(exist_ok=True)
    with tempfile.NamedTemporaryFile(mode="w", dir=REPORTS, delete=False, encoding="utf-8") as out:
        json.dump(data, out, ensure_ascii=False, indent=2)
        out.write("\n")
    Path(out.name).replace(REPORTS / "grandes.json")
    with tempfile.NamedTemporaryFile(mode="w", dir=REPORTS, delete=False,
                                     encoding="utf-8", newline="") as out:
        writer = csv.writer(out)
        writer.writerow(["bytes_originales", "semilla", "motor", "operacion", "origen",
                         "repeticion", "cruzada", "segundos", "cpu_usuario_s", "cpu_sistema_s",
                         "cpu_total_s", "MiB_por_s", "bytes_rar", "sha256_original",
                         "sha256_extraido", "rarust_identicos", "error"])
        for case in data["cases"]:
            for row in case["runs"]:
                duration = row["seconds"]
                speed = "" if row.get("error") else round(case["bytes"]/MIB/duration, 5)
                writer.writerow([case["bytes"], case["seed"], row["engine"], row["operation"],
                                 row["source"], row["repetition"], row["cross"], duration,
                                 row["user_seconds"], row["system_seconds"], row["cpu_seconds"],
                                 speed, row.get("archive_bytes", ""), case["sha256"],
                                 row.get("sha256", ""), case["identical"].get(str(row["repetition"]), ""),
                                 row.get("error", "")])
    Path(out.name).replace(REPORTS / "grandes.csv")


def benchmark(data, official, index, size, *, warmup=False):
    seed = 730000 + index
    with tempfile.TemporaryDirectory(prefix="medicion-", dir=PROJECT/"target") as tmp:
        root = Path(tmp)
        print(f"\nGenerando {size:,} bytes · semilla {seed}", flush=True)
        start = time.monotonic()
        generate(root / INPUT, size, seed)
        case = dict(bytes=size, seed=seed, generation_seconds=time.monotonic()-start,
                    sha256=digest(root / INPUT), identical={}, runs=[])
        if not warmup:
            data["cases"].append(case)
            save(data)
        for repetition in range(1, (1 if warmup else data["rounds"]) + 1):
            shift = (index + repetition - 2) % len(ENGINES)
            order = ENGINES[shift:] + ENGINES[:shift]
            print("Calentamiento" if warmup else f"Pasada {repetition}/{data['rounds']}", flush=True)
            for engine in order:
                run(root, case, official, engine, "c", "original", repetition)
                if not warmup:
                    save(data)
            # shallow=False fuerza la comparación de contenido; evitar la caché entre rondas.
            filecmp.clear_cache()
            same = filecmp.cmp(root/"rarust.rar", root/"rarust1.rar", shallow=False)
            case["identical"][str(repetition)] = same
            if not same:
                raise RuntimeError("Los RAR de RARust automático y de un hilo difieren.")
            for engine in order:
                run(root, case, official, engine, "x", engine, repetition)
                if not warmup:
                    save(data)
            if not warmup and repetition == 1:
                for engine, source in (("rarust", "rar"), ("rar", "rarust")):
                    run(root, case, official, engine, "x", source, repetition)
                    save(data)


def info(*args):
    return subprocess.check_output(args, text=True).strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repeticiones", type=int, default=1,
                        help="pasadas por tamaño, aparte del calentamiento (por defecto 1)")
    parser.add_argument("--rar", default="rar", help="ruta a la CLI oficial o su nombre en PATH")
    args = parser.parse_args()
    if args.repeticiones < 1:
        parser.error("Indica al menos una repetición.")
    path = shutil.which(args.rar)
    if not path or not RARUST.is_file():
        parser.error("Se necesitan rar en PATH o --rar RUTA y target/release/rarust compilado.")
    official = str(Path(path).resolve())
    banner = subprocess.run([official, "-?"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                            stdin=subprocess.DEVNULL).stdout.decode(errors="replace")
    version = re.search(r"RAR\s+([0-9.]+)", banner)
    data = dict(date=datetime.now().astimezone().isoformat(timespec="seconds"),
                cpu=info("sysctl", "-n", "machdep.cpu.brand_string"), os="macOS " + platform.mac_ver()[0],
                cores=int(info("sysctl", "-n", "hw.logicalcpu")),
                ram_gib=int(info("sysctl", "-n", "hw.memsize"))//2**30,
                rarust=info(RARUST, "--version").split()[-1],
                rar=version.group(1) if version else "sin versión indicada",
                python=platform.python_version(), rarust_sha256=digest(RARUST),
                rar_sha256=digest(Path(official)), rounds=args.repeticiones,
                warmup_bytes=WARMUP, cases=[], complete=False)
    print(data["cpu"], data["os"], "RARust", data["rarust"], "RAR", data["rar"], flush=True)
    started = time.monotonic()
    benchmark(data, official, 0, WARMUP, warmup=True)
    try:
        for i in (1, 2, 3):
            benchmark(data, official, i, i * GB)
        data["complete"] = True
    finally:
        data["elapsed_seconds"] = time.monotonic() - started
        save(data)
    print("Resultados en benchmarks/grandes.json y benchmarks/grandes.csv", flush=True)


if __name__ == "__main__":
    main()
