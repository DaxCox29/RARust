# RARust 0.6.0 · Compilación, pruebas y rendimiento

[English](development.md) · [Volver al README](../README.es.md) · [Cómo funciona el motor](engine.es.md) · [Terminal y API de Rust](reference.es.md)

Ejecuta los comandos desde la carpeta que contiene [Cargo.toml](../Cargo.toml). Una vez instaladas las herramientas necesarias, puedes compilar el motor y ejecutar las pruebas sin conexión. Solo las comparaciones opcionales de velocidad utilizan el ejecutable oficial de RAR.

## Compilar la herramienta de terminal

Usa Rust 1.89 o posterior con Cargo y un enlazador nativo. El proyecto utiliza la edición 2024 de Rust y su biblioteca estándar. [Cargo.lock](../Cargo.lock) contiene un único paquete, el propio proyecto.

```sh
cargo build --release --offline --locked
./target/release/rarust --version
```

La versión esperada es `RARust 0.6.0`. Las pruebas y las mediciones buscan el ejecutable optimizado en `target/release/`. Si personalizaste la carpeta de salida de Cargo, añade `--target-dir target` al compilar para estos scripts.

## Compilar la aplicación para macOS

Usa macOS 14 o posterior y las herramientas de desarrollo de Apple con Swift 6 y el SDK de macOS. Comprueba la versión activa con `xcrun swiftc --version`.

```sh
bash macos/build.sh
codesign --verify --deep --strict RARust.app
./RARust.app/Contents/Resources/rarust --version
```

[El script de compilación](../macos/build.sh) genera el motor optimizado y la interfaz SwiftUI para la arquitectura actual, crea el icono, firma el paquete y lo verifica localmente. **Reemplaza la copia de RARust.app que hay en el proyecto** tras comprobar su identificador. La firma es local, de tipo ad hoc. Mantén intacto el paquete para que la aplicación encuentre el motor en `Contents/Resources`. Si modificas el código Rust, vuelve a compilar la aplicación para actualizar su copia interna del motor.

## Ejecutar las pruebas

Para ejecutar solo las pruebas unitarias de Rust, usa `cargo test --offline --locked`. Para ejecutar el conjunto completo, añade rustfmt, Clippy, Python 3.9 o posterior y `bsdtar` con soporte para RAR clásico y RAR 5. En macOS con `xcrun`, el script también compila pruebas en Swift 6.

```sh
bash tests/check.sh
```

[El script de pruebas](../tests/check.sh) se detiene en el primer comando que falla. Comprueba el formato, trata los avisos de Clippy como errores, ejecuta las pruebas de Rust y genera un binario optimizado. Las pruebas de integración comparan los árboles extraídos con `bsdtar` y comprueban los enlaces simbólicos, la extracción selectiva y los eventos de progreso. Las pruebas de Swift cubren ambos idiomas, los tiempos estimados, la selección de carpetas y los listados grandes.

Usa `bash tests/check.sh --extensa` para añadir casos de tamaños, distancias y límites de bloque. Para incluir **muestras de confianza**, sustituye las rutas siguientes por carpetas que contengan los archivos `.rar` directamente en su interior.

```sh
bash tests/check.sh --extensa /ruta/a/muestras-rar5
python3 tests/legacy.py --extensa /ruta/a/muestras-rar34
```

[Las pruebas modernas](../tests/interop.py) comparan los nombres y el contenido extraído con el resultado de `bsdtar`. [Las pruebas clásicas](../tests/legacy.py) listan, verifican y extraen las muestras proporcionadas con RARust. El segundo comando requiere el ejecutable optimizado. Para probar solo la selección, ejecuta `python3 tests/seleccion.py target/release/rarust`.

## Interpretar los resultados históricos

Los informes guardados corresponden a **versiones anteriores** en un Apple M5 con RAR 7.30. Para conocer el rendimiento de la versión 0.6.0 hay que repetir la medición. Ambos informes HTML están en español.

| Datos | Versión y mediciones | Archivos |
| --- | --- | --- |
| Tres archivos sintéticos de 1, 2 y 3 GB decimales | RARust 0.3.0, una pasada cronometrada por tamaño y configuración | [Informe](../benchmarks/Grandes.html) · [CSV](../benchmarks/grandes.csv) · [JSON](../benchmarks/grandes.json) · [Formatos](../benchmarks/formatos.csv) |
| 104 MiB de texto, datos binarios, ruido y archivos pequeños | RARust 0.1.0, cinco pasadas cronometradas por caso | [Informe](../benchmarks/Velocidad.html) · [CSV](../benchmarks/mediciones.csv) · [JSON](../benchmarks/resultados.json) |

Por ejemplo, en la prueba de 104 MiB, RARust comprimió a **68,64 MiB/s** con un hilo. RAR alcanzó **48,40 MiB/s** con un hilo y un diccionario de 256 KiB, y **77,25 MiB/s** en automático. La configuración de RAR cambia el resultado de la comparación.

En la prueba de 6 GB, RARust en automático tardó **10,51 s** en comprimir y generó **2,72 GB**. RAR en automático tardó **72,69 s** y generó **2,14 GB**. Para comparar la extracción, conviene usar los mismos archivos comprimidos. Al extraer los tres archivos creados por RARust, RARust tardó **4,76 s** y RAR **18,01 s**. Al extraer los tres creados por RAR, RARust tardó **29,53 s** y RAR **6,55 s**. Las mediciones dependen del contenido, la estructura del archivo, el equipo y la configuración.

## Repetir una comparación en macOS

Instala por separado el comando oficial `rar` en el `PATH` y compila RARust en modo `release`. Los scripts de archivos grandes y formatos también aceptan `--rar /ruta/absoluta/a/rar`. Reserva unos 20 GB libres para las pruebas de archivos grandes.

**Guarda una copia de los informes que quieras conservar.** Los scripts reemplazan los archivos correspondientes en `benchmarks/`. La prueba de archivos grandes guarda resultados parciales durante la ejecución. Los generadores de HTML leen las mediciones guardadas y reemplazan los archivos HTML sin ejecutar los compresores.

| Tarea | Comando | Salida en `benchmarks/` |
| --- | --- | --- |
| Prueba rápida de 32 MB por formato | `python3 tests/formatos.py` | Solo en la terminal |
| Medir 1, 2 y 3 GB | `python3 tests/grandes.py --repeticiones 1` | `grandes.json`, `grandes.csv` |
| Añadir resultados de RAR clásico y RAR 7 | `python3 tests/formatos.py --grandes` | `formatos.csv` |
| Generar el informe de archivos grandes | `python3 benchmarks/grandes.py` | `Grandes.html` |
| Medir el conjunto mixto de 104 MiB | `python3 tests/velocidad.py --repeticiones 5` | `resultados.json`, `mediciones.csv` |
| Generar el informe de datos mixtos | `python3 benchmarks/informe.py` | `Velocidad.html` |

Ejecuta los pasos de archivos grandes en el orden de la tabla. [La prueba de formatos](../tests/formatos.py) requiere una [medición de archivos grandes](../tests/grandes.py) completa con las mismas huellas de los ejecutables. Regenera las entradas, comprueba sus huellas SHA-256 y mide ambos lectores sobre cada archivo creado por RARust. Conserva los dos ejecutables sin cambios entre estos pasos.

La prueba de archivos grandes usa 10 MB para el calentamiento, rota el orden de ejecución y registra por separado el tiempo de reloj y el tiempo de CPU. RARust usa RAR 5 con un diccionario de 256 KiB. RAR usa compresión normal con el modo sólido desactivado. En automático, RAR elige su diccionario. Con un hilo, RAR comprime con 256 KiB. La extracción cruzada se mide una vez por tamaño en la primera pasada.

La generación de datos y las comprobaciones SHA-256 quedan fuera del intervalo cronometrado. Los informes dividen los MiB originales entre los segundos de reloj. Si hay varias pasadas, suman las medianas de tiempo de cada conjunto antes de calcular la velocidad total. Aumenta `--repeticiones` para evaluar la variación.
