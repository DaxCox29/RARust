"""Genera un informe autónomo de las mediciones locales guardadas en resultados.json."""

import json
import math
from dataclasses import dataclass
from datetime import datetime
from html import escape
from pathlib import Path
from statistics import median

ROOT = Path(__file__).resolve().parent
MIB = 1024**2
LABELS = {"rarust": "RARust", "rar": "RAR · auto", "rar1": "RAR · 1 hilo"}
CASES = {"texto": "Texto", "binario": "Binario", "ruido": "Ruido", "pequenos": "Archivos pequeños"}


def number(value, digits=0):
    return f"{value:,.{digits}f}".translate(str.maketrans(",.", " ,"))


def size(value):
    for unit, scale in (("GiB", MIB * 1024), ("MiB", MIB), ("KiB", 1024)):
        if value >= scale:
            return f"{number(value / scale, 2)} {unit}"
    return f"{number(value)} bytes"


def seconds(value):
    return f"{number(value, 3)} s" if value >= 0.01 else f"{number(value * 1000, 2)} ms"


@dataclass
class Row:
    label: str
    original: int
    files: int
    durations: dict
    archives: dict

    def duration(self, engine, operation, source=None):
        creator = "original" if operation == "c" else source or engine
        return self.durations[engine, operation, creator]

    def speed(self, engine, operation, source=None):
        return self.original / MIB / self.duration(engine, operation, source)


def load_rows(data):
    rows = []
    for case in data["cases"]:
        durations, archives = {}, {}
        for run in case["runs"]:
            key = run["engine"], run["operation"], run["source"]
            samples = run["seconds"]
            if (key in durations or not samples or len(samples) != data["rounds"]
                    or any(s <= 0 or not math.isfinite(s) for s in samples)):
                raise ValueError(f"Serie duplicada o inválida para {case['name']} {key}")
            durations[key] = median(samples)
            if run["operation"] == "c":
                archives[run["engine"]] = run["archive_bytes"]
        if case["bytes"] <= 0:
            raise ValueError("El conjunto debe tener al menos un byte.")
        rows.append(Row(CASES.get(case["name"], escape(case["name"])),
                        case["bytes"], case["files"], durations, archives))

    if not rows:
        raise ValueError("No hay mediciones.")
    # Sumar los tiempos de los conjuntos, nunca promediar sus tasas de transferencia.
    total = Row("Total", sum(r.original for r in rows), sum(r.files for r in rows),
                {key: sum(r.durations[key] for r in rows) for key in rows[0].durations},
                {e: sum(r.archives[e] for r in rows) for e in LABELS})
    return rows, total


def bar(value, maximum):
    return (f'<div class="track" aria-hidden="true">'
            f'<div style="width:{100 * value / maximum:.4f}%"></div></div>')


def overview(total, operation):
    title = "Compresión" if operation == "c" else "Extracción"
    fastest = max(total.speed(e, operation) for e in LABELS)
    bars = []
    for engine, label in LABELS.items():
        speed = total.speed(engine, operation)
        bars.append(f"""
        <div class="series {engine}">
          <div class="values"><b>{label}</b><span><strong>{number(speed, 2)}</strong> MiB/s</span></div>
          {bar(speed, fastest)}
          <small>{seconds(total.duration(engine, operation))} en total</small>
        </div>""")
    diff = (total.duration("rarust", operation) / total.duration("rar", operation) - 1) * 100
    if abs(diff) < 0.05:
        comparison = "La diferencia de tiempo entre RARust y RAR automático fue inferior al 0,05 %."
    else:
        comparison = (f'RARust tardó <b>un {number(abs(diff), 1)} % '
                      f'{"más" if diff > 0 else "menos"}</b> que RAR automático.')
    return f'<article><h3>{title}</h3>{"".join(bars)}<p>{comparison}</p></article>'


def table(rows, caption, operation=None, source=None):
    """Con source fijo, la comparación emplea exactamente el mismo RAR de entrada."""
    engines = ("rarust", "rar") if source else tuple(LABELS)
    heads = "".join(f'<th scope="col" class="{e}"><span>{LABELS[e]}</span></th>' for e in engines)
    body = []
    for row in rows:
        detail = f'{size(row.original)} · {number(row.files)} {"archivo" if row.files == 1 else "archivos"}'
        cells = [f'<th scope="row">{row.label}<small>{detail}</small></th>']
        if operation:
            fastest = max(row.speed(e, operation, source) for e in engines)
        for e in engines:
            if operation:
                speed = row.speed(e, operation, source)
                value = f'{number(speed, 2)} MiB/s'
                secondary = seconds(row.duration(e, operation, source))
                chart = bar(speed, fastest)
            else:
                packed = row.archives[e]
                value = f'<span title="{number(packed)} bytes">{size(packed)}</span>'
                ratio = packed / row.original * 100
                secondary = f'{number(ratio, 2)} %' if ratio >= 0.005 else '&lt; 0,01 %'
                if packed != row.original and abs(ratio - 100) < 0.005:
                    secondary = f'{"+" if packed > row.original else "−"}{number(abs(packed - row.original))} bytes'
                chart = ""
            cells.append(f'<td class="{e}" data-label="{LABELS[e]}"><b>{value}</b>'
                         f'<small>{secondary}</small>{chart}</td>')
        body.append(f'<tr>{"".join(cells)}</tr>')
    return f"""<table><caption>{caption}</caption>
      <thead><tr><th scope="col">Datos originales</th>{heads}</tr></thead>
      <tbody>{"".join(body)}</tbody></table>"""


STYLE = """
* { box-sizing: border-box }
:root { --ink:#152235; --muted:#556376; --line:#dce2e8; --fill:#f2f5f8 }
body { margin:0; background:white; color:var(--ink); font:16px/1.48 system-ui,sans-serif;
       font-variant-numeric:tabular-nums }
main { margin:auto; max-width:1100px; padding:36px clamp(18px,4vw,48px) 54px }
header { border-bottom:1px solid var(--line); padding-bottom:30px }
header div,.values { display:flex; align-items:baseline; justify-content:space-between; gap:12px }
header div { color:var(--muted); font-size:.86rem; flex-wrap:wrap }
header b { color:#bd460d; letter-spacing:.09em; font-size:.78rem; text-transform:uppercase }
h1,h2,h3,p,dl,dd { margin:0 }
h1,h2,h3,caption { line-height:1.16; letter-spacing:-.035em }
h1 { font-size:clamp(2.1rem,5vw,3.6rem); margin:20px 0 12px }
h2 { font-size:clamp(1.55rem,3vw,2.02rem); margin:0 0 9px }
h3 { font-size:1.35rem }
p { color:var(--muted); max-width:82ch }
section { margin-top:38px }
.charts { display:grid; grid-template-columns:repeat(2,minmax(0,1fr)); gap:20px; margin-top:22px }
article { padding:24px; border:1px solid var(--line); border-radius:18px }
article p { border-top:1px solid var(--line); padding-top:14px; margin-top:16px; font-size:.93rem }
article p b { color:var(--ink) }
.series { margin-top:16px }
.rarust { --color:#cf4a0b }
.rar { --color:#2d5db9 }
.rar1 { --color:#087565 }
.values span { color:var(--muted); font-size:.85rem }
.values strong { color:var(--ink); font-size:1.18rem; letter-spacing:-.02em }
small { display:block; color:var(--muted); font-weight:450; font-size:.81rem; margin-top:3px }
.track { background:#e6ebef; height:11px; border-radius:9px; margin-top:5px; overflow:hidden }
.track div { height:100%; background:var(--color); border-radius:9px }
table { border-collapse:collapse; width:100%; font-size:.93rem; margin-top:26px; table-layout:fixed }
caption { text-align:left; font-size:1.25rem; font-weight:700; margin-bottom:12px }
th,td { padding:12px 14px; text-align:right; border-bottom:1px solid var(--line) }
th:first-child { text-align:left; width:28% }
thead th { background:var(--fill); color:var(--muted); font-size:.84rem }
thead span { color:var(--color) }
tbody tr:last-child { background:#f8fafb }
td .track { height:4px; border-radius:4px; margin-top:7px }
td .track div { margin-left:auto }
dl { margin:20px 0 }
dl div { display:grid; grid-template-columns:170px 1fr; padding:12px 0; border-top:1px solid var(--line) }
dt { font-weight:650 }
dd { color:var(--muted) }
code { padding:2px 5px; background:var(--fill); color:var(--ink); border-radius:4px }
footer { font-size:.9rem; color:var(--muted); margin-top:24px }
footer a { display:inline-block; margin-top:12px; color:#2d5db9; text-underline-offset:3px }
@media screen and (max-width:740px) {
  main { padding-top:24px }
  .charts { grid-template-columns:1fr; gap:16px }
  article { padding:18px }
  dl div { display:block }
  dt { margin-bottom:4px }
  table,tbody,tr,td,th,caption { display:block }
  thead { position:absolute; clip-path:inset(50%); height:1px; overflow:hidden }
  th:first-child { width:100%; padding:10px; background:var(--fill); border:0 }
  tbody th small { margin-top:0 }
  td { display:grid; grid-template-columns:1.05fr 1.25fr .8fr; align-items:baseline;
       column-gap:5px; padding:9px 10px; font-size:clamp(.75rem,3.6vw,.92rem) }
  td::before { content:attr(data-label); text-align:left; color:var(--color); font-weight:650 }
  td small { margin:0; font-size:.95em }
  td .track { grid-column:1 / -1; margin-top:5px }
  td .track div { margin-left:0 }
}
@media print {
  @page { size:A4; margin:14mm }
  body { print-color-adjust:exact; -webkit-print-color-adjust:exact }
  main { padding:0 }
  html { font-size:12px }
  section { margin-top:22px }
  section + section { break-before:page; margin-top:0 }
  table,article { break-inside:avoid }
  th,td { padding:7px 9px }
  td .track { margin-top:4px }
  table { margin-top:18px }
  dl div { padding:8px 0 }
  section:last-of-type { break-before:auto; break-inside:avoid }
}
"""


def render(data):
    rows, total = load_rows(data)
    all_rows = [*rows, total]
    version = escape(str(data["rar"]))
    rarust = escape(str(data["rarust"]))
    try:
        date = datetime.fromisoformat(data["date"]).strftime("%d/%m/%Y · %H:%M")
    except ValueError:
        date = escape(data["date"])
    hardware = (f'{escape(data["cpu"])} · {number(data["cores"])} núcleos · '
                f'{number(data["ram_gib"])} GiB de RAM · {escape(data["os"])}')
    return f"""<!doctype html>
<html lang="es"><head>
<meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Velocidad de RARust y RAR</title><style>{STYLE}</style>
</head><body><main>
<header>
  <div><b>Prueba local de rendimiento</b><span>{date}</span></div>
  <h1>RARust frente a RAR</h1>
  <p>{hardware}</p>
</header>
<section>
  <h2>Velocidad total</h2>
  <p>{size(total.original)} de datos sintéticos en {number(total.files)} archivos.
  Cada configuración extrae sus propios archivos RAR. Una barra más larga indica mayor velocidad.
  Las escalas de compresión y extracción son independientes.</p>
  <div class="charts">{overview(total, "c")}{overview(total, "x")}</div>
</section>
<section>
  <h2>Velocidad por tipo de datos</h2>
  <p>La prueba combina texto, datos binarios, ruido difícil de comprimir y una carpeta de archivos pequeños.
  Cada celda muestra la velocidad y el tiempo mediano. La barra más larga de cada fila
  corresponde a la configuración más rápida para ese conjunto.</p>
  {table(all_rows, "Compresión", "c")}
  {table(all_rows, "Extracción de los archivos propios", "x")}
</section>
<section>
  <h2>Extracción del mismo archivo</h2>
  <p>En cada fila, ambos programas leen exactamente el mismo archivo comprimido.
  Así se puede comparar la extracción manteniendo constante el trabajo que hizo el compresor.</p>
  {table(all_rows, "Archivos creados por RARust", "x", "rarust")}
  {table(all_rows, "Archivos creados por RAR con ajustes automáticos", "x", "rar")}
</section>
<section>
  <h2>Tamaño de los archivos RAR</h2>
  <p>El porcentaje indica cuánto ocupa el archivo RAR respecto al original, incluidas las cabeceras.
  Si la variación es inferior al 0,005 %, se muestra la diferencia en bytes.</p>
  {table(all_rows, "Tamaño final y porcentaje del original")}
</section>
<section>
  <h2>Cómo se hizo la prueba</h2>
  <dl>
    <div><dt>RARust</dt><dd>Versión {rarust}, compilación <code>release</code> de un hilo.</dd></div>
    <div><dt>RAR · auto</dt><dd>RAR {version} con <code>-m3 -s-</code>.
    Selección automática del número de hilos y del diccionario.</dd></div>
    <div><dt>RAR · 1 hilo</dt><dd>RAR {version} con <code>-m3 -s- -mt1 -md256k</code>.
    Un hilo y diccionario de 256 KiB al comprimir.</dd></div>
    <div><dt>Mediciones</dt><dd>Una pasada de calentamiento y {number(data["rounds"])} mediciones
    por prueba, con caché caliente. Los tiempos de la línea de comandos incluyen el inicio del proceso,
    la lectura, la escritura y el cierre.</dd></div>
    <div><dt>Velocidad</dt><dd>Se divide el tamaño original en MiB por la mediana de los segundos.
    Para cada total se divide la suma de los tamaños originales por la suma de los tiempos medianos.
    Cada MiB equivale a 1 048 576 bytes.</dd></div>
    <div><dt>Integridad</dt><dd>Tras la extracción se compararon las huellas SHA-256 de los archivos
    con las de los originales. Esa comprobación quedó fuera del tiempo medido.</dd></div>
  </dl>
</section>
<footer>Los resultados corresponden a este Mac y estos datos. Pueden cambiar con el contenido, el equipo y la carga del sistema.
  <br><a href="mediciones.csv" download>Descargar las mediciones en CSV</a></footer>
</main></body></html>
"""


if __name__ == "__main__":
    results = json.loads((ROOT / "resultados.json").read_text(encoding="utf-8"))
    output = ROOT / "Velocidad.html"
    output.write_text(render(results), encoding="utf-8")
    print(output)
