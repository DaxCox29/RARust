"""Compara la velocidad de lectura de archivos creados por RARust con la de RAR.

Sin argumentos usa 32 MB por formato. Con --grandes repite las entradas de
tests/grandes.py en los formatos clásico y 7. Genera benchmarks/formatos.csv.
"""
import argparse
import csv
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

from grandes import generate, digest, RARUST, REPORTS, INPUT


def timed(args, cwd):
    start = time.perf_counter_ns()
    p = subprocess.run(args, cwd=cwd, stdin=subprocess.DEVNULL,
                       stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    elapsed = (time.perf_counter_ns() - start) / 1e9
    if p.returncode:
        raise RuntimeError(f"{p.args!r}. {p.stdout.decode(errors='replace')}")
    return elapsed


def measure(official, size, seed, versions, expected=None):
    with tempfile.TemporaryDirectory(dir=RARUST.parent.parent) as tmp:
        root = Path(tmp)
        data = root / INPUT
        print(f"Generando {size:,} bytes", flush=True)
        generate(data, size, seed)
        original = digest(data)
        if expected is not None and original != expected:
            raise ValueError("No se pudo reproducir la entrada de la medición principal.")
        for version in versions:
            name = f"v{version}.rar"
            arc = root / name
            packed_time = timed([RARUST, "c", "--format", version, "--threads", "0", name, INPUT], root)
            row = dict(bytes_originales=size, semilla=seed, formato=version, bytes_rar=arc.stat().st_size,
                       rarust_comprimir_s=packed_time, sha256_original=original)
            print(f"  RAR {version} · RARust c {packed_time:.3f} s · {arc.stat().st_size:,} bytes", flush=True)
            readers = [("rar", [official, "x", "-cfg-", "-idq", name, "salida/"]),
                       ("rarust", [RARUST, "x", "--threads", "0", name, "salida"])]
            if (seed + int(version)) % 2:
                readers.reverse()
            for tool, args in readers:
                elapsed = timed(args, root)
                dest = root / "salida"
                output = dest / INPUT
                if list(dest.iterdir()) != [output] or output.is_symlink() or not output.is_file():
                    raise ValueError("Salida inesperada en la medición de extracción.")
                restored = digest(output)
                if restored != original:
                    raise ValueError(f"{tool} extrajo datos distintos en RAR {version}.")
                row[tool + "_extraer_s"] = elapsed
                row["sha256_" + tool] = restored
                print(f"  RAR {version} · {tool} x {elapsed:.3f} s · SHA-256 correcto", flush=True)
                shutil.rmtree(dest)
            arc.unlink()
            yield row


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--grandes", action="store_true")
    parser.add_argument("--rar", default="rar")
    args = parser.parse_args()
    official = shutil.which(args.rar)
    if not official:
        parser.error("Se necesita la herramienta RAR para medir la velocidad.")
    if not args.grandes:
        list(measure(official, 32_000_000, 7345, ("3", "4", "5", "7")))
        return
    report = json.loads((REPORTS / "grandes.json").read_text(encoding="utf-8"))
    if not report["complete"] or report["rarust_sha256"] != digest(RARUST) or report["rar_sha256"] != digest(Path(official)):
        parser.error("Primero ejecuta tests/grandes.py con los mismos binarios.")
    list(measure(official, report["warmup_bytes"], 730000, ("4", "7")))
    rows = []
    for i, case in enumerate(report["cases"]):
        versions = ("7", "3") if i % 2 else ("4", "7")
        rows.extend(measure(official, case["bytes"], case["seed"], versions, case["sha256"]))
    for row in rows:
        row["medicion_principal"] = report["date"]
    with (REPORTS / "formatos.csv").open("w", encoding="utf-8", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)
    print("Resultados en benchmarks/formatos.csv")


if __name__ == "__main__":
    main()
