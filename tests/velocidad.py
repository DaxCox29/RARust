"""Compara las dos CLI en macOS. Se ejecuta aparte del motor y de sus pruebas."""

import argparse
import csv
import hashlib
import json
import platform
import re
import shutil
import statistics
import subprocess
import tempfile
import time
from datetime import datetime
from pathlib import Path
from random import Random

from corpus import generate, MIB

PROJECT = Path(__file__).resolve().parents[1]
RARUST = PROJECT / "target" / "release" / "rarust"
REPORTS = PROJECT / "benchmarks"
ENGINES = ("rarust", "rar", "rar1")


def digest(path):
    fingerprint = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(MIB), b""):
            fingerprint.update(chunk)
    return fingerprint.hexdigest()


def manifest(root):
    return {
        p.relative_to(root).as_posix(): None if p.is_dir() else digest(p)
        for p in root.rglob("*")
    }


def command(engine, operation, archive, folder, official):
    if engine == "rarust":
        return [str(RARUST), operation, "--threads", "1", archive, folder]
    opts = ["-cfg-", "-idq"]
    if engine == "rar1":
        opts += ["-mt1"]
    if operation == "c":
        opts += ["-m3", "-s-"]
        if engine == "rar1":
            opts += ["-md256k"]
        return [official, "a", *opts, archive, folder]
    return [official, "x", *opts, archive, folder + "/"]


def measure(args, cwd):
    start = time.perf_counter_ns()
    result = subprocess.run(args, cwd=cwd, stdin=subprocess.DEVNULL,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    seconds = (time.perf_counter_ns() - start) * 1e-9
    if result.returncode:
        raise RuntimeError(f"{args!r}: {result.stdout.decode(errors='replace')}")
    return seconds


def benchmark(folder, rounds, official):
    root = folder.parent
    name = folder.name
    expected = manifest(folder)
    raw_size = sum((folder / p).stat().st_size for p, v in expected.items() if v is not None)
    count = sum(x is not None for x in expected.values())
    data = {"name": name, "bytes": raw_size, "files": count, "runs": []}
    print(f"\n{name} · {count} archivos · {raw_size // MIB} MiB", flush=True)
    files = {engine: f"{engine}.rar" for engine in ENGINES}
    # Comprimir en cada pasada. Los dos lectores reciben exactamente el mismo
    # archivo al medir la extracción cruzada de cada combinación.
    groups = [
        [(e, "c", "original") for e in ENGINES],
        [(e, "x", e) for e in ENGINES] + [("rarust", "x", "rar"), ("rar", "x", "rarust")],
    ]
    rng = Random(730)
    for group in groups:
        for engine, operation, source in group:
            data["runs"].append(dict(engine=engine, operation=operation, source=source, seconds=[]))
    for index in range(rounds + 1):
        for operation in ("c", "x"):
            pending = [row for row in data["runs"] if row["operation"] == operation]
            rng.shuffle(pending)
            for row in pending:
                engine = row["engine"]
                producer = engine if operation == "c" else row["source"]
                archive = files[producer]
                target = name if operation == "c" else "destino"
                args = command(engine, operation, archive, target, official)
                if operation == "c":
                    (root / archive).unlink(missing_ok=True)
                seconds = measure(args, root)
                if operation == "x":
                    output = root / target
                    if list(output.iterdir()) != [output / name] or manifest(output / name) != expected:
                        raise RuntimeError(f"Datos diferentes en {name}: {args!r}")
                    shutil.rmtree(output)
                if index:
                    row["seconds"].append(round(seconds, 9))
                    row.setdefault("sizes", []).append((root / archive).stat().st_size)
        print("  " + ("calentamiento" if not index else f"pasada {index}/{rounds}"), flush=True)
    for row in data["runs"]:
        row["archive_bytes"] = int(statistics.median(row["sizes"]))
        throughput = raw_size / MIB / statistics.median(row["seconds"])
        print(f'  {row["engine"]:7} {row["operation"]} {row["source"]:8} {throughput:7.2f} MiB/s')
    return data


def info(*args):
    return subprocess.check_output(args, text=True).strip()


def export(results):
    REPORTS.mkdir(exist_ok=True)
    (REPORTS / "resultados.json").write_text(
        json.dumps(results, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    with (REPORTS / "mediciones.csv").open("w", newline="", encoding="utf-8") as stream:
        writer = csv.writer(stream)
        writer.writerow(["conjunto", "archivos", "bytes_originales", "motor", "operacion",
                         "origen", "repeticion", "segundos", "MiB_por_s", "bytes_rar"])
        for case in results["cases"]:
            for row in case["runs"]:
                for n, (seconds, size) in enumerate(zip(row["seconds"], row["sizes"]), 1):
                    writer.writerow([case["name"], case["files"], case["bytes"], row["engine"],
                                     row["operation"], row["source"], n, seconds,
                                     round(case["bytes"] / MIB / seconds, 4), size])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repeticiones", default=5, type=int)
    args = parser.parse_args()
    if args.repeticiones < 1:
        parser.error("Indica al menos una repetición.")
    official = shutil.which("rar")
    if not official or not RARUST.is_file():
        parser.error("Se necesitan rar en el PATH y target/release/rarust compilado.")
    version = subprocess.run([official, "-?"], stdout=subprocess.PIPE,
                             stderr=subprocess.STDOUT, text=True).stdout
    results = dict(
        date=datetime.now().astimezone().isoformat(timespec="seconds"),
        cpu=info("sysctl", "-n", "machdep.cpu.brand_string"),
        os="macOS " + platform.mac_ver()[0],
        ram_gib=int(info("sysctl", "-n", "hw.memsize")) // 2**30,
        cores=int(info("sysctl", "-n", "hw.logicalcpu")),
        rar=re.search(r"RAR\s+([0-9.]+)", version).group(1),
        rarust=info(str(RARUST), "--version").split()[-1],
        rarust_sha256=digest(RARUST), rar_sha256=digest(Path(official)),
        python=platform.python_version(), rounds=args.repeticiones, cases=[],
    )
    print(results["cpu"], results["os"], "RAR", results["rar"], "RARust", results["rarust"])
    with tempfile.TemporaryDirectory(prefix="rarust-mediciones-") as tmp:
        for folder in generate(Path(tmp)).values():
            results["cases"].append(benchmark(folder, args.repeticiones, official))
    export(results)
    print("Resultados guardados en", REPORTS)


if __name__ == "__main__":
    main()
