"""Convierte grandes.json en Grandes.html sin lanzar los compresores."""

import csv
import json
from dataclasses import dataclass
from datetime import datetime
from html import escape
from pathlib import Path
from statistics import median

from informe import MIB, STYLE, bar, number, seconds, size

ROOT = Path(__file__).resolve().parent
GB = 1_000_000_000
LABELS = {
    "rarust": "RARust · auto",
    "rar": "RAR · auto",
    "rarust1": "RARust · 1 hilo",
    "rar1": "RAR · 1 hilo",
}
CROSS = {"rarust": "RARust lee RAR", "rar": "RAR lee RARust"}


@dataclass
class Measurement:
    raw: int
    wall: float
    cpu: float
    packed: int

    @property
    def speed(self):
        return self.raw / MIB / self.wall


def results(data):
    """Separa pasadas propias y cruzadas antes de calcular cualquier agregado."""
    if not data["complete"] or [case["bytes"] for case in data["cases"]] != [GB, 2*GB, 3*GB]:
        raise ValueError("Faltan mediciones. Espera a que termine tests/grandes.py.")
    rows, crossed = {}, {}
    rounds = data["rounds"]
    for case in data["cases"]:
        raw = case["bytes"]
        if not all(case["identical"].get(str(i)) is True for i in range(1, rounds+1)):
            raise ValueError("Falta confirmar la igualdad de los archivos de RARust.")
        for run in case["runs"]:
            if run["operation"] == "x" and not run.get("error") and run["sha256"] != case["sha256"]:
                raise ValueError("La huella SHA-256 de una extracción no coincide.")
        main = [r for r in case["runs"] if not r["cross"]]
        rows[raw] = {}
        for engine in LABELS:
            for op in ("c", "x"):
                samples = [r for r in main if r["engine"] == engine and r["operation"] == op]
                if len(samples) != rounds or any(r.get("error") for r in samples):
                    raise ValueError(f"Faltan pasadas correctas para {raw}, {engine}, {op}.")
                rows[raw][engine, op] = Measurement(
                    raw, median(r["seconds"] for r in samples),
                    median(r["cpu_seconds"] for r in samples),
                    int(median(r["archive_bytes"] for r in samples)))
        crossed[raw] = {}
        for reader, creator in (("rarust", "rar"), ("rar", "rarust")):
            run, = [r for r in case["runs"] if r["cross"] and r["engine"] == reader
                    and r["source"] == creator and r["repetition"] == 1]
            crossed[raw][reader] = run.get("error") or Measurement(
                raw, run["seconds"], run["cpu_seconds"], run["archive_bytes"])
    total = sum(rows)
    rows[total] = {key: Measurement(
        total, sum(row[key].wall for row in rows.values()), sum(row[key].cpu for row in rows.values()),
        sum(row[key].packed for row in rows.values())) for key in rows[GB]}
    return rows, crossed


def chart(total, op, title):
    fastest = max(total[engine, op].speed for engine in LABELS)
    bars = []
    for engine, label in LABELS.items():
        run = total[engine, op]
        bars.append(f"""
        <div class="series {engine}">
          <div class="values"><b>{label}</b><span><strong>{number(run.speed, 2)}</strong> MiB/s</span></div>
          {bar(run.speed, fastest)}
          <small>{seconds(run.wall)} de reloj · {seconds(run.cpu)} de CPU</small>
        </div>""")
    auto = total["rarust", op]
    factor = auto.speed / total["rarust1", op].speed
    diff = (auto.speed / total["rar", op].speed - 1) * 100
    comparison = ("En automático, la diferencia de velocidad fue inferior al 0,05 %."
                  if abs(diff) < .05 else
                  f'En automático, RARust procesó un <b>{number(abs(diff), 1)} % '
                  f'{"más" if diff > 0 else "menos"}</b> de datos por segundo que RAR.')
    return f"""<article><h3>{title}</h3>{"".join(bars)}
      <p>{comparison}<br>Velocidad de RARust en automático frente a un hilo
      <b>×{number(factor, 2)}</b>.</p></article>"""


def size_comparison(total):
    packed = total["rarust", "c"].packed
    baseline = total["rar", "c"].packed
    difference = packed - baseline
    if difference == 0:
        return f"En automático, los dos programas ocuparon {size(packed)} en total cada uno."
    ratio = abs(difference) * 100 / baseline
    percentage = "menos del 0,01 %" if ratio < .005 else f"{number(ratio, 2)} %"
    return (f"En automático, los archivos de RARust ocuparon {size(packed)} en total y los de RAR "
            f"{size(baseline)}. RARust ocupó <b>{size(abs(difference))} "
            f'{"más" if difference > 0 else "menos"}</b> ({percentage} respecto a RAR).')


def table(rows, caption, kind):
    labels = CROSS if kind == "cross" else LABELS
    heads = "".join(f'<th scope="col" class="{e}"><span>{label}</span></th>' for e, label in labels.items())
    body = []
    for raw, row in rows.items():
        title = f"{raw // GB} GB" if raw <= 3 * GB else f"Total · {raw // GB} GB"
        cells = [f'<th scope="row">{title}<small>{number(raw)} bytes</small></th>']
        if kind in ("c", "x"):
            fastest = max(row[e, kind].speed for e in labels)
        for engine, label in labels.items():
            if kind == "size":
                packed = row[engine, "c"].packed
                cell = (f'<b title="{number(packed)} bytes">{size(packed)}</b>'
                        f'<small>{number(packed/raw*100, 2)} % del original</small>')
            else:
                run = row[engine] if kind == "cross" else row[engine, kind]
                if isinstance(run, str):
                    cell = f'<b class="error">Falló</b><small class="reason">{escape(run)}</small>'
                else:
                    cell = (f'<b>{number(run.speed, 2)} MiB/s</b>'
                            f'<small>{seconds(run.wall)} de reloj<span class="cpu">'
                            f'{seconds(run.cpu)} de CPU</span></small>')
                    if kind != "cross":
                        cell += bar(run.speed, fastest)
            cells.append(f'<td class="{engine}" data-label="{label}">{cell}</td>')
        body.append(f'<tr>{"".join(cells)}</tr>')
    return f"""<table class="{kind}"><caption>{caption}</caption>
      <thead><tr><th scope="col">Datos originales</th>{heads}</tr></thead>
      <tbody>{"".join(body)}</tbody></table>"""


def format_comparison(data, rows, crossed):
    """Ambos lectores reciben el mismo archivo dentro de cada fila."""
    path = ROOT / "formatos.csv"
    if not path.is_file():
        return ""
    cases = {c["bytes"]: c for c in data["cases"]}
    measurements = {}
    for raw, case in cases.items():
        if any(isinstance(v, str) for v in crossed[raw].values()):
            return ""
        measurements[raw] = {
            "RARust · RAR 5": (
                rows[raw]["rarust", "c"].wall, rows[raw]["rarust", "c"].packed,
                rows[raw]["rarust", "x"].wall, crossed[raw]["rar"].wall),
            "RAR oficial": (
                rows[raw]["rar", "c"].wall, rows[raw]["rar", "c"].packed,
                crossed[raw]["rarust"].wall, rows[raw]["rar", "x"].wall),
        }
    with path.open(encoding="utf-8", newline="") as stream:
        for row in csv.DictReader(stream):
            raw = int(row["bytes_originales"])
            if row["medicion_principal"] != data["date"]:
                return ""
            if any(row[key] != cases[raw]["sha256"] for key in
                   ("sha256_original", "sha256_rar", "sha256_rarust")):
                raise ValueError("Datos de entrada o salida distintos en formatos.csv.")
            label = "RARust · RAR 3/4" if row["formato"] in ("3", "4") else "RARust · RAR 7"
            if label in measurements[raw]:
                raise ValueError("Medición de formato duplicada.")
            measurements[raw][label] = (float(row["rarust_comprimir_s"]), int(row["bytes_rar"]),
                                        float(row["rarust_extraer_s"]), float(row["rar_extraer_s"]))
    labels = ["RARust · RAR 3/4", "RARust · RAR 5", "RARust · RAR 7", "RAR oficial"]
    aggregate = {key: tuple(map(sum, zip(*(case[key] for case in measurements.values()))))
                 for key in labels}
    headings = ["Comprimir", "Tamaño final", "Extraer con RARust", "Extraer con RAR"]
    heads = "".join(f'<th scope="col">{label}</th>' for label in headings)

    def comparison_table(title, case):
        body = []
        for label in labels:
            create, packed, read_ours, read_rar = case[label]
            values = [seconds(create), size(packed), seconds(read_ours), seconds(read_rar)]
            cells = []
            for index, (heading, value) in enumerate(zip(headings, values)):
                faster = (index == 2 and read_ours < read_rar) or (index == 3 and read_rar < read_ours)
                content = f'<b class="faster">{value}</b>' if faster else value
                cells.append(f'<td data-label="{heading}"><span>{content}</span></td>')
            body.append(f'<tr><th scope="row">{label}</th>{"".join(cells)}</tr>')
        return f"""<table class="formats"><caption>{title}</caption>
          <thead><tr><th scope="col">Creador y formato</th>{heads}</tr></thead>
          <tbody>{"".join(body)}</tbody></table>"""

    tables = comparison_table("Total de los tres archivos · 6 GB", aggregate)
    for raw, case in measurements.items():
        tables += comparison_table(f"Archivo de {raw // GB} GB", case)
    return f"""<section>
    <h2>Los dos lectores ante el mismo archivo</h2>
    <p>Cada fila corresponde a un único tipo de archivo comprimido. Las últimas dos columnas
    comparan los lectores sobre los mismos bytes. El menor tiempo de extracción aparece en
    <b class="faster">verde</b>. Todos los procesos usan el modo automático.</p>
    <p>Se reutilizaron las mediciones principales de RAR 5 y RAR oficial. Para RAR 3/4 y 7,
    RARust comprimió los mismos datos en una pasada adicional por formato y tamaño,
    tras un calentamiento de 10 MB. Se comprobaron los SHA-256 de las 12 extracciones adicionales.
    RAR 3 y 4 comparten formato. RARust lee ese formato en un hilo.</p>
    {tables}
    <p><a href="formatos.csv" download>Descargar las mediciones adicionales en CSV</a></p>
    </section>"""


def render(data):
    rows, crossed = results(data)
    raw = sum(c["bytes"] for c in data["cases"])
    total = rows[raw]
    legend = "".join(f'<li class="{engine}">{label}</li>' for engine, label in LABELS.items())
    failures = sum(isinstance(run, str) for row in crossed.values() for run in row.values())
    own = len(data["cases"]) * data["rounds"] * len(LABELS)
    pairs = len(data["cases"]) * data["rounds"]
    successful = len(crossed) * len(CROSS) - failures
    status = (f"En {successful} de {len(crossed)*len(CROSS)} extracciones cruzadas se comprobó que los "
              "datos coincidían con los originales mediante SHA-256.")
    if failures:
        status += " Las celdas con errores muestran el motivo del fallo."
    date = datetime.fromisoformat(data["date"]).strftime("%d/%m/%Y · %H:%M")
    rounds = data["rounds"]
    repeats = ("Una pasada por tamaño y configuración, sin estimar variabilidad."
               if rounds == 1 else
               f"{rounds} pasadas por tamaño y configuración. Se tomó la mediana de cada medida.")
    return f"""<!doctype html>
<html lang="es"><head>
<meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>RARust y RAR con archivos de 1 a 3 GB</title><style>{STYLE}
.rarust1 {{ --color:#087565 }}
.rar1 {{ --color:#7746a2 }}
.legend {{ display:flex; flex-wrap:wrap; gap:6px 24px; margin:16px 0 0; padding:0;
           font-size:.87rem; font-weight:600; list-style:none }}
.legend li {{ display:flex; align-items:center; gap:7px }}
.legend li::before {{ content:""; width:.75em; height:.75em; border-radius:50%; background:var(--color) }}
.values {{ flex-wrap:wrap; gap:2px 8px }}
.values span {{ white-space:nowrap }}
.cpu {{ display:block }}
.comparison {{ margin-bottom:10px; color:var(--ink) }}
.cross tbody tr:last-child, .formats tbody tr:last-child {{ background:white }}
.faster {{ color:#087565 }}
table.formats {{ break-inside:avoid }}
@media screen and (max-width:740px) {{ table.formats td {{ grid-template-columns: 1fr 1fr }} }}
.error {{ color:#ad3110 }}
.reason {{ overflow-wrap:anywhere }}
footer a {{ margin-right:18px }}
@media (min-width:741px), print {{
  table:not(.cross) th:first-child {{ width:22% }}
  table:not(.cross) :is(th,td) {{ padding-inline:9px }}
}}
@media screen and (min-width:741px) and (max-width:930px) {{
  .charts {{ gap:12px }}
  article {{ padding:15px }}
  table, .values {{ font-size:.87rem }}
  table:not(.cross) :is(th,td) {{ padding-inline:6px }}
  table small, thead th {{ font-size:.77rem }}
}}
@media screen and (max-width:740px) {{
  .legend {{ display:grid; grid-template-columns:1fr 1fr; column-gap:6px }}
  td {{ grid-template-columns:1.25fr 1.15fr 1fr }}
  td .track, .reason {{ grid-column:1 / -1 }}
}}
@media screen and (max-width:425px) {{
  .legend {{ font-size:.76rem }}
  td {{ grid-template-columns:1fr 1fr; row-gap:3px }}
  td small {{ grid-column:1 / -1 }}
  .cpu {{ display:inline }}
  .cpu::before {{ content:" · " }}
  td .track {{ margin-top:0 }}
}}
@media print {{
  section:last-of-type {{ break-before:page }}
  article {{ padding:16px }}
  .series {{ margin-top:10px }}
  td small {{ line-height:1.28 }}
}}
</style></head><body><main>
<header>
  <div><b>Prueba local de rendimiento</b><span>{date}</span></div>
  <h1>RARust y RAR con archivos de 1 a 3 GB</h1>
  <p>{escape(data["cpu"])} · {number(data["cores"])} núcleos lógicos · {number(data["ram_gib"])} GiB de RAM · {escape(data["os"])}</p>
</header>
<section>
  <h2>Rendimiento total</h2>
  <p>Tres archivos sintéticos de 1, 2 y 3 GB, medidos por separado.
  Para comparar los {raw//GB} GB se suman los tiempos de cada tamaño.
  Cada configuración extrae sus propios archivos. Las barras más largas indican mayor velocidad
  dentro de cada gráfico. Al usar un hilo, RAR también limita el diccionario de compresión a 256 KiB.</p>
  <ul class="legend" aria-label="Configuraciones">{legend}</ul>
  <div class="charts">{chart(total, "c", "Compresión")}{chart(total, "x", "Extracción")}</div>
</section>
<section>
  <h2>Velocidad y tiempo por tamaño</h2>
  <p>El tiempo de reloj mide la espera real. El tiempo de CPU suma los segundos de usuario
  y sistema de todos los hilos, por lo que puede superar el de reloj.
  Las barras se comparan dentro de cada fila.</p>
  {table(rows, "Compresión", "c")}
  {table(rows, "Extracción de archivos propios", "x")}
</section>
<section>
  <h2>Tamaño e integridad</h2>
  <p class="comparison">{size_comparison(total)}</p>
  <p>Los {pairs} pares de archivos producidos por RARust en automático y con un hilo fueron
  idénticos byte a byte. Las {own} extracciones propias coincidieron con el SHA-256 original.</p>
  {table(rows, "Tamaño del RAR y porcentaje del original", "size")}
  <h2 style="margin-top:32px">Extracción cruzada</h2>
  <p>Cada programa en automático extrajo el archivo creado por el otro en la primera pasada.
  Estos tiempos se excluyen de los totales. {status}</p>
  {table(crossed, "Lectura del archivo del otro programa", "cross")}
</section>
{format_comparison(data, rows, crossed)}
<section>
  <h2>Cómo se hizo la prueba</h2>
  <dl>
    <div><dt>Datos sintéticos</dt><dd>Un archivo individual por tamaño, escrito íntegramente en disco.
    Cada MB contiene un 40 % de registros HTTP sintéticos, un 30 % de bytes pseudoaleatorios y
    un 30 % de segmentos de 5 kB reordenados dentro de grupos de 50 kB. Semillas en orden de tamaño
    {", ".join(str(c["seed"]) for c in data["cases"])}.</dd></div>
    <div><dt>RARust {escape(data["rarust"])}</dt><dd>Compilación <code>release</code> con formato RAR 5
    predeterminado y diccionario de 256 KiB en ambos modos. Compresión <code>c</code> y extracción <code>x</code> con
    <code>--threads 0</code> en automático y <code>--threads 1</code> con un hilo.</dd></div>
    <div><dt>RAR {escape(data["rar"])} · auto</dt><dd>Selección automática de hilos y diccionario.
    Compresión <code>a -m3 -s- -cfg- -idq</code> y extracción <code>x -cfg- -idq</code>.</dd></div>
    <div><dt>RAR · 1 hilo</dt><dd>Se añadió <code>-mt1</code> tanto al comprimir como al extraer.
    En la compresión se añadió también <code>-md256k</code> para usar un diccionario de 256 KiB.
    La diferencia respecto al modo automático puede depender de ambos ajustes.</dd></div>
    <div><dt>Orden</dt><dd>Calentamiento de cada configuración con un archivo independiente de
    {data["warmup_bytes"]//1_000_000} MB. Ejecuciones secuenciales, con orden rotativo por tamaño
    y pasada. {repeats}</dd></div>
    <div><dt>Cronometraje</dt><dd>Incluye inicio de la herramienta, lectura, escritura y cierre.
    La generación de datos, la comparación de archivos y las comprobaciones SHA-256 se hicieron
    fuera del intervalo medido. La comparación principal duró {seconds(data["elapsed_seconds"])},
    incluidos el calentamiento y las comprobaciones.</dd></div>
    <div><dt>Unidades</dt><dd>1 GB equivale a 1 000 000 000 bytes. Para calcular MiB/s se
    dividen los bytes originales entre 1 048 576 y entre los segundos de reloj.
    Los totales usan la suma de tamaños y la suma de tiempos.</dd></div>
  </dl>
</section>
<footer>Los resultados dependen del equipo, los datos y la carga del sistema.
<br><a href="grandes.csv" download>Mediciones en CSV</a><a href="grandes.json" download>Datos completos en JSON</a></footer>
</main></body></html>"""


if __name__ == "__main__":
    report = render(json.loads((ROOT / "grandes.json").read_text(encoding="utf-8")))
    output = ROOT / "Grandes.html"
    output.write_text(report, encoding="utf-8")
    print(output)
