# RARust 0.6.0 · Terminal y API de Rust

[English](reference.md) · [Volver al README](../README.es.md) · [Cómo funciona el motor](engine.es.md) · [Compilación y pruebas](development.es.md)

## Terminal

Usa `./target/release/rarust` tras compilar en modo `release` o `./RARust.app/Contents/Resources/rarust` si tienes la aplicación para macOS. En la sintaxis siguiente, `rarust` representa cualquiera de esas rutas.

```text
rarust c [--format N] [--threads N] [--progress] SALIDA.rar ENTRADA ...
rarust l ARCHIVO.rar
rarust t [--threads N] [--progress] ARCHIVO.rar
rarust x [--threads N] [--progress] [SELECCIÓN] ARCHIVO.rar DESTINO [LÍMITE_MiB]
rarust --help
rarust --version
```

Escribe primero el comando, después las opciones y al final las rutas. Usa `--` para terminar las opciones antes de una ruta que empiece por dos guiones. Encierra entre comillas las rutas con espacios. Para consultar la ayuda, ejecuta `rarust` sin argumentos o añade `-h`, `--help` o `ayuda`. Las opciones `-V` y `--version` muestran la versión.

| Comando | Alias | Función |
| --- | --- | --- |
| `c` | `crear` | Crea un RAR nuevo con uno o varios archivos o carpetas. La carpeta que contendrá el RAR debe existir. |
| `l` | `listar` | Lee el índice e imprime una fila por entrada en el orden del RAR, con campos separados por tabulaciones. |
| `t` | `verificar` | Descomprime los archivos normales, exige CRC32 y comprueba sus tamaños y sumas sin guardar una copia extraída. |
| `x` | `extraer` | Recupera todo el RAR o una selección. El destino es la propia carpeta nueva. Su carpeta superior debe existir. |

| Opción | Comandos | Valores y comportamiento |
| --- | --- | --- |
| `--format N` | `c` | `3` o `4` para RAR clásico, `5` para el formato predeterminado, `7` para el algoritmo más reciente. |
| `--threads N` | `c`, `t`, `x` | `0` o la omisión de esta opción elige automáticamente los hilos disponibles hasta un máximo de 32. `1` solicita trabajo en serie. De `2` a `32` se fija un límite de hilos. |
| `--progress` | `c`, `t`, `x` | Envía eventos de progreso a la salida de errores. |
| `--include RUTA` | `x` | Selecciona un archivo, enlace o árbol completo por su ruta dentro del RAR. Repite la opción para combinar elementos. |
| `--selection-stdin` | `x` | Lee nombres de entradas individuales desde la entrada estándar. Es incompatible con `--include`. |
| `LÍMITE_MiB` | `x` | Último argumento opcional. Entero no negativo con valor predeterminado de `65536` MiB, equivalente a 64 GiB. El valor cero admite cero bytes de archivos normales. |

### Elegir una carpeta o archivos concretos

Ejecuta estos comandos desde la raíz del proyecto tras [compilar en modo release](development.es.md). Crean un directorio temporal nuevo y muestran su ruta en la última línea.

```sh
rarust=./target/release/rarust
export RARUST_LANG=es
work=$(mktemp -d "${TMPDIR:-/tmp}/rarust.XXXXXX")
"$rarust" c --format 5 --threads 4 "$work/project.rar" src Cargo.toml
"$rarust" l "$work/project.rar"
"$rarust" t --threads 1 --progress "$work/project.rar"
"$rarust" x --include src/read --include Cargo.toml "$work/project.rar" "$work/tree" 64
printf '%s\n' src/main.rs src/lib.rs |
  "$rarust" x --selection-stdin "$work/project.rar" "$work/pair"
"$rarust" x "$work/project.rar" "$work/all"
printf '%s\n' "$work"
```

| Carpeta | Contenido esperado |
| --- | --- |
| `tree` | `Cargo.toml` y todo lo que hay dentro de `src/read/`. El archivo de nombre similar `src/read.rs` queda fuera. El límite de salida es de 64 MiB. |
| `pair` | Solo `src/main.rs` y `src/lib.rs`, con la carpeta que los contiene. |
| `all` | El árbol completo de `src` y `Cargo.toml`. |

Copia las rutas de `l` tal como aparecen, incluidas las mayúsculas y cualquier carpeta superior omitida en la vista previa gráfica. Las rutas se comparan literalmente, con `/` como separador y sin barra final. RARust trata los comodines como caracteres normales. Las comillas evitan que el intérprete de comandos los expanda.

- **Selección recursiva.** `--include` reconoce una carpeta aunque solo exista como prefijo de las rutas de sus hijos. Un elemento se extrae una sola vez aunque varias opciones lo incluyan.
- **Selección exacta.** `--selection-stdin` acepta un nombre de entrada UTF-8 por línea, hasta 100 000 líneas y 32 MiB más 100 000 bytes. El nombre de un directorio selecciona únicamente su propio registro. Incluye sus hijos de forma explícita. La aplicación genera esta lista a partir de las casillas.
- **Errores de selección.** Una lista vacía, un nombre vacío o cualquier entrada inexistente detienen la operación antes de crear el destino. Toda selección requiere un índice global válido. El lector puede saltar los datos de un archivo independiente ajeno a la selección. Solo procesa el historial sólido que necesita, con un límite separado igual al de la salida solicitada.

## Salida y automatización

La [herramienta de terminal](../src/main.rs) devuelve `0` cuando termina correctamente, incluso si hay avisos. Los errores controlados devuelven `1` y envían un diagnóstico a la salida de errores. Al crear, verificar o extraer, el resumen se escribe en la salida estándar. Revisa los avisos, en especial si se omitieron enlaces o faltaban sumas de comprobación. Para obtener contadores estructurados usa la API de Rust.

### Formato del listado

`l` imprime texto UTF-8 sin fila de encabezados. Sus cuatro campos se separan mediante tabulaciones. El primer campo conserva los mismos identificadores en ambos idiomas. Este ejemplo representa una carpeta y un archivo de tres bytes almacenado sin compresión.

```text
carpeta	0	0	demo
archivo	3	3	demo/a.txt
```

| Campo | Significado |
| --- | --- |
| 1 | `archivo` para un archivo normal, `carpeta` para un directorio, `enlace` para un enlace simbólico |
| 2 | Tamaño original en bytes según la entrada |
| 3 | Tamaño empaquetado en bytes, sin cabeceras |
| 4 | Ruta relativa completa dentro del RAR |
| 5, opcional | Atributo oculto de DOS o Windows, `0` o `1`. La vista previa aplica una regla adicional para nombres que empiezan con punto. |

### Eventos de progreso

Con `--progress`, lee la salida de errores mientras se ejecuta el proceso. Interpreta como eventos únicamente las líneas que empiezan por `RARUST` seguido de una tabulación. Conserva los campos vacíos, incluido el último. Cada registro contiene siete campos UTF-8 separados por tabulaciones.

```text
RARUST	work	0	3	1	1	demo/a.txt
```

| Campo | Significado |
| --- | --- |
| 1 | Texto literal `RARUST` |
| 2 | `scan` al inspeccionar las entradas, `work` al procesar los datos, `done` al terminar |
| 3 y 4 | Bytes sin comprimir procesados y bytes sin comprimir totales |
| 5 y 6 | Posición del archivo normal, empezando por uno, y cantidad de archivos normales. El índice vale cero antes del primero. |
| 7 | Ruta relativa de la entrada. Puede estar vacía durante el recuento o la inicialización y queda vacía al terminar. |

El motor limita la mayoría de actualizaciones a una cada 90 ms aproximadamente. Los archivos pequeños pueden completarse entre actualizaciones. Las carpetas y los enlaces no suman bytes a los contadores de progreso. En la extracción parcial, estos contadores cubren los archivos normales seleccionados. Comprueba el evento `done` y el estado final del proceso para detectar la finalización, incluso en operaciones de cero bytes. La aplicación puede ocultar un nombre que sí aparece en la salida de terminal.

### Variables de entorno

| Variable | Efecto |
| --- | --- |
| `RARUST_LANG=en` | Ayuda, resúmenes y diagnósticos traducidos al inglés. Otros valores usan español. Se conservan las rutas y los identificadores del listado. |
| `RARUST_LIST_ATTRIBUTES=1` | Añade el quinto campo a `l`. |
| `RARUST_BILINGUAL_SUMMARY=1` | Devuelve el resumen en español, una tabulación y el resumen en inglés para que la aplicación pueda cambiar de idioma tras la operación. Los avisos pueden ocupar varias líneas. |

Las dos últimas opciones se activan por la presencia de la variable. Para desactivarlas, elimina la variable del entorno. El [componente de Swift que invoca el motor](../macos/Engine.swift) las configura en las operaciones correspondientes.

## Biblioteca de Rust

Para usar esta copia desde un proyecto vecino de Cargo, añade la dependencia local en su `Cargo.toml`. Ajusta la ruta relativa al nombre real de la carpeta.

```toml
[dependencies]
rarust = { path = "../RARUST" }
```

Guarda este programa en el `src/main.rs` del proyecto vecino. Ejecuta allí `cargo run --offline` en una carpeta donde aún no existan `project.rar` ni `restored`. El programa comprime el código y el manifiesto, lista y verifica el RAR y después recupera y compara solo el archivo principal.

```rust
use rarust::{Format, Progress, ProgressEvent, Selection, Stage};
use std::{fs, io, path::{Path, PathBuf}};

fn main() -> io::Result<()> {
    let archive = Path::new("project.rar");
    let inputs = [PathBuf::from("src"), PathBuf::from("Cargo.toml")];
    rarust::create_with(archive, &inputs, Format::Rar5, 0)?;
    for entry in rarust::list(archive)? {
        println!("{}\t{}", entry.size, entry.name);
    }
    rarust::test(archive)?;

    let paths = [String::from("src/main.rs")];
    let mut report = |e: &ProgressEvent| {
        if e.stage == Stage::Work && e.index > 0 {
            eprintln!("{}/{} {}", e.index, e.files, e.name);
        }
    };
    let summary = rarust::extract_selected_progress(
        archive,
        Path::new("restored"),
        64_u64 * 1024 * 1024,
        0,
        Selection::Exact(&paths),
        &mut Progress::new(&mut report),
    )?;
    assert_eq!(summary.files, 1);
    assert_eq!(fs::read("src/main.rs")?, fs::read("restored/src/main.rs")?);
    assert!(!Path::new("restored/Cargo.toml").exists());
    Ok(())
}
```

### Operaciones públicas

El [módulo raíz de la biblioteca](../src/lib.rs) exporta estas funciones. Devuelven `std::io::Result<Summary>`, salvo `list`, que devuelve `std::io::Result<Vec<Entry>>`. Las rutas son `&Path`, las entradas son `&[PathBuf]`, el número de hilos es `usize` y **los límites de la biblioteca se expresan en bytes** (`u64`).

| Función | Argumentos en orden |
| --- | --- |
| `create` | archivo RAR, entradas. Usa `Format::Rar5` e hilos automáticos. |
| `create_with` | archivo RAR, entradas, formato, hilos |
| `create_progress` | archivo RAR, entradas, formato, hilos, progreso |
| `list` | archivo RAR |
| `test` | archivo RAR |
| `test_with` | archivo RAR, hilos |
| `test_progress` | archivo RAR, hilos, progreso |
| `extract` | archivo RAR, destino, límite |
| `extract_with` | archivo RAR, destino, límite, hilos |
| `extract_progress` | archivo RAR, destino, límite, hilos, progreso |
| `extract_selected_progress` | archivo RAR, destino, límite, hilos, selección, progreso |

- `Format` ofrece `Classic`, `Rar5` y `Rar7`. El lector detecta el formato automáticamente.
- `Selection::All` recupera el archivo completo. `Selection::Include(&names)` aplica una selección recursiva. `Selection::Exact(&names)` selecciona entradas concretas. Ambas reciben una referencia a una secuencia de `String`.
- Pasa `&mut Progress::default()` para trabajar en silencio. `Progress::new` recibe una referencia a una función o cierre mutable que acepta `&ProgressEvent`. Los eventos exponen `stage`, `done`, `total`, `index`, `files` y `name`. Las etapas son `Stage::Scan`, `Stage::Work` y `Stage::Done`. El hilo coordinador ejecuta la función de progreso.

### Interpretar los resultados

`Entry` expone `name`, `format`, `directory`, `hidden`, `link`, `size`, `packed`, `method`, `crc` y `solid`. El campo opcional `link` contiene la ruta literal del destino. El campo opcional `crc` contiene el CRC32 almacenado. Un listado correcto deja pendiente la comprobación de los datos de los archivos normales.

| Campos de `Summary` | Interpretación |
| --- | --- |
| `files`, `directories` | Archivos normales y directorios con entrada explícita que abarca la operación. Las carpetas superiores creadas de forma implícita carecen de entrada propia. |
| `links`, `blocked_links` | Todos los enlaces que abarca la operación y el subconjunto que no se puede restaurar. Tras extraer, la diferencia indica cuántos se restauraron. |
| `first_blocked`, `first_blocked_absolute` | Descripción opcional del primer enlace omitido y su destino, junto con un indicador de si el destino empieza por `/`. |
| `original` | Suma en bytes de los tamaños sin comprimir de los archivos normales incluidos. |
| `archive` | Tamaño del RAR completo en operaciones globales. En una selección, suma de los tamaños empaquetados de las entradas elegidas, sin cabeceras. |
| `without_crc` | Número de archivos normales sin CRC32 registrado. La verificación completa rechaza esos RAR. |
| `system_reader` | Indica si el lector de PPMd clásico utilizó la herramienta del sistema. |

La creación y la extracción requieren destinos nuevos. Si falla el procesamiento, RARust intenta eliminar la salida parcial que creó. Si se interrumpe el proceso, revisa el destino antes de repetirlo. Puedes consultar el código de [escritura](../src/write.rs), [lectura](../src/read.rs), [selección](../src/read/selection.rs) y [progreso](../src/progress.rs).
