# RARust 0.6.0

[English](README.md) · **Español** · [Licencia](#licencia)

Crea, explora, verifica y extrae archivos **RAR 3/4, RAR 5 y RAR 7** en tu Mac. RARust incluye una aplicación en SwiftUI, una herramienta de terminal y una biblioteca de Rust. Puedes recuperar un solo archivo, combinar carpetas y archivos sueltos o extraer la copia completa.

El compresor está escrito en Rust con la biblioteca estándar. La aplicación procesa los datos en tu Mac y ejecuta el motor `rarust` incluido en el paquete. Funciona sin instalar RAR, WinRAR ni UnRAR. Para decodificar algunos archivos clásicos con PPMd utiliza `/usr/bin/bsdtar` del sistema.

| Guía | Qué encontrarás |
| --- | --- |
| [Cómo funciona el motor](docs/engine.es.md) | Ejemplo de compresión paso a paso, estructura del RAR, descompresión, sumas de comprobación y trabajo en paralelo |
| [Terminal y API de Rust](docs/reference.es.md) | Comandos, opciones, reglas de selección, eventos de progreso, códigos de salida y ejemplos de la biblioteca |
| [Compilación, pruebas y rendimiento](docs/development.es.md) | Requisitos, creación de la aplicación para macOS, pruebas, metodología y resultados históricos |

## Primeros pasos en macOS

Abre `RARust.app` en la carpeta del proyecto. La compilación local está preparada para Apple Silicon con macOS 14 o posterior. Lleva firma local y carece de notarización de Apple. Si solo tienes el código fuente, sigue la [guía de compilación](docs/development.es.md).

La aplicación se inicia en español. Pulsa el engranaje **Configuración** o usa **⌘,** cuando no haya operaciones en curso. En **Idioma** puedes elegir **Español** o **English**. RARust recuerda el idioma y la opción **Mostrar archivos ocultos**.

### Crear un archivo RAR

1. Elige **Comprimir**. Arrastra archivos o carpetas a la ventana o pulsa **Elegir archivos o carpetas…**.
2. Empieza con **RAR 5** y los hilos de CPU en **Automático**. Para lectores antiguos, elige **RAR 3/4 clásico**. Usa **RAR 7** cuando el lector de destino admita esa variante.
3. Pulsa **Comprimir…**, elige un nombre nuevo y guarda el RAR. Pulsa **Mostrar en Finder** para localizarlo.

Cada elemento conserva el último componente de su ruta. Si añades `trabajo/fotos` y `personal/fotos` a la vez, las dos carpetas se llamarían `fotos` en la raíz. Cambia el nombre de una de ellas o selecciona las carpetas que las contienen para mantener las rutas separadas.

### Recuperar solo lo que necesitas

1. Elige **Extraer** y abre un archivo `.rar`. Pulsa el nombre o la flecha de una carpeta para desplegarla.
2. Marca las casillas de los archivos y carpetas que quieras recuperar. Al marcar una carpeta se incluye todo su contenido, **también los elementos ocultos**. Puedes desmarcar archivos concretos para excluirlos. Una raya en la casilla indica que solo se ha seleccionado parte de la carpeta.
3. Pulsa **Extraer selección…** y elige dónde guardar el resultado. Si dejas todas las casillas sin marcar, el botón indica **Extraer todo…**.
4. Después de una extracción parcial, **Volver al archivo** te permite hacer otra selección sin abrir el RAR de nuevo.

Al contraer carpetas u ocultar archivos se conservan las marcas. **Desmarcar todo** las elimina. Sin selección, el contador indica los elementos del nivel que estás viendo. Con una selección, cuenta las entradas marcadas en todos los niveles, incluidas las carpetas que tienen una entrada propia en el RAR.

**¿Dónde quedó mi archivo?** La vista previa entra directamente en una carpeta contenedora única si tiene hijos visibles. La extracción conserva la ruta completa. Si `fotos.rar` contiene `fotos/viaje/mar.jpg` y eliges `Descargas`, la aplicación crea `Descargas/fotos/fotos/viaje/mar.jpg`. Si ya existe `Descargas/fotos`, la nueva carpeta se numera a partir de `fotos 2`. En la terminal puedes elegir el nombre del destino.

### Verificar una copia de seguridad

Pulsa **Verificar** para comprobar **todo el RAR**, incluso si solo has marcado algunos elementos. RARust revisa las cabeceras, descomprime los archivos normales sin guardarlos y compara sus tamaños y sumas de comprobación CRC32 con los valores registrados.

**Integridad verificada** significa que esas comprobaciones han pasado. Si faltaba un archivo al crear la copia, esta prueba no puede detectarlo. Para comprobar una copia de seguridad, revisa también el listado y prueba a recuperar algún archivo importante. Si un archivo normal carece de CRC32, la verificación completa falla. Aún puede ser posible extraerlo con un aviso.

## Probarlo en la terminal

Ejecuta el ejemplo desde la raíz del proyecto con Rust 1.89 o posterior y Cargo. Crea una carpeta temporal, comprime la carpeta `src` del proyecto junto con `Cargo.toml`, verifica el RAR y recupera un solo archivo. Si las copias coinciden, `cmp` termina sin mostrar mensajes.

```sh
cargo build --release --locked --offline
rarust=./target/release/rarust
export RARUST_LANG=es
work=$(mktemp -d "${TMPDIR:-/tmp}/rarust.XXXXXX")
"$rarust" c --format 5 --threads 0 "$work/demo.rar" src Cargo.toml
"$rarust" l "$work/demo.rar"
"$rarust" t "$work/demo.rar"
"$rarust" x --include src/lib.rs "$work/demo.rar" "$work/restore"
cmp src/lib.rs "$work/restore/src/lib.rs"
printf '%s\n' "$work"
```

Si ya tienes la aplicación de macOS, sustituye las dos primeras líneas por `rarust=./RARust.app/Contents/Resources/rarust`. Tanto el RAR nuevo como el destino de extracción deben tener nombres disponibles. Consulta la [referencia](docs/reference.es.md) para hacer selecciones múltiples, ajustar límites y automatizar tareas.

## Cómo funciona el motor

1. **Exploración.** RARust recorre las carpetas, valida las rutas relativas y recoge los tamaños y destinos de los enlaces. Lee el contenido de los archivos a medida que los procesa.
2. **Compresión.** El codificador divide cada archivo en bloques de hasta 256 KiB. El algoritmo LZ sustituye secuencias de bytes repetidas por una distancia y una longitud. La codificación Huffman asigna menos bits a los símbolos frecuentes. Los archivos de menos de 24 bytes y los que no ahorrarían espacio se guardan sin comprimir.
3. **Escritura.** Varios hilos pueden preparar bloques o lotes de entradas pequeñas en paralelo. Un coordinador los escribe en orden, registra tamaños y sumas CRC32 y cierra el RAR. El motor crea archivos no sólidos, lo que permite descomprimir cada archivo de forma independiente.
4. **Lectura y recuperación.** El lector construye un índice a partir de las cabeceras. Salta los datos independientes que no se eligieron, reconstruye los archivos seleccionados y comprueba sus tamaños y sumas disponibles. En un RAR sólido, un archivo puede necesitar el historial de compresión de otros anteriores. RARust procesa ese historial sin guardar esos archivos.

Durante una operación, el círculo muestra el avance en bytes sin comprimir. El tiempo restante se estima con la velocidad media desde el inicio del procesamiento de datos. El recuento, la lectura del historial sólido y las comprobaciones finales pueden requerir tiempo adicional. Usar más hilos ayuda sobre todo cuando los bloques son independientes. La [guía del motor](docs/engine.es.md) explica estas decisiones con ejemplos y enlaces al código.

## Compatibilidad y límites

Todas las opciones producen archivos `.rar`. El formato describe cómo se codifican los datos dentro del contenedor. Un programa reciente también puede crear archivos con una codificación anterior.

| Formato | Escritura | Lectura |
| --- | --- | --- |
| RAR 3/4 clásico | `--format 3` y `4` eligen el mismo formato clásico | Datos almacenados, LZ clásico, flujos sólidos compatibles, algunos RAR con PPMd y ciertos filtros |
| RAR 5 | Predeterminado, algoritmo de compresión de versión 0 | Métodos 0 a 5, grupos sólidos compatibles y filtros Delta, x86 y ARM |
| RAR 7 | Contenedor moderno, algoritmo de compresión de versión 1 | Tablas de distancias ampliadas, diccionarios fraccionarios y variante con tablas compatibles |

- **Alcance.** Quedan fuera los RAR con contraseña, divididos en volúmenes o autoextraíbles, las redirecciones de Windows y algunos filtros antiguos o combinaciones de PPMd.
- **Tamaño.** La aplicación y la terminal admiten por defecto hasta 64 GiB de salida en archivos normales. La terminal permite fijar otro límite en MiB. En una extracción parcial, el límite se aplica por separado a la selección y al historial sólido necesario.
- **Índice.** Se admiten hasta 100 000 entradas, 32 MiB en total para nombres y destinos de enlaces, 4096 bytes UTF-8 por ruta y 128 componentes por ruta. El sistema de archivos de destino puede imponer límites menores.
- **Metadatos.** RARust restaura la fecha de modificación de los archivos normales cuando está disponible. Los permisos, propietarios, atributos extendidos y listas de control de acceso originales no se restauran. Un script extraído puede necesitar que le devuelvas el permiso de ejecución.

### Archivos ocultos y enlaces simbólicos

La configuración controla la visibilidad de los nombres que empiezan con punto, `__MACOSX` y las entradas con el atributo oculto de Windows o DOS. El filtro afecta a la vista previa y a los selectores de archivos. Al comprimir o extraer una carpeta se incluyen también sus elementos ocultos.

Para guardar un enlace simbólico Unix, añade la carpeta que lo contiene. RARust registra la ruta de destino sin copiar el contenido al que apunta. Al extraer, primero escribe los archivos y al final restaura los enlaces admitidos. Si eliges un enlace sin incluir el archivo al que apunta, el destino puede faltar.

Se admiten enlaces relativos internos. En macOS, `bin/python3` también puede apuntar a `/usr/bin/python3` o `/Library/Developer/CommandLineTools/usr/bin/python3` si el ejecutable instalado pasa las comprobaciones de ruta, propietario y permisos. RARust informa de los enlaces omitidos y conserva sus rutas en el archivo. Consulta el [tratamiento de enlaces](src/paths.rs).

## Solución de problemas

| Síntoma | Qué hacer |
| --- | --- |
| La vista muestra pocas carpetas y la selección cuenta miles de elementos | Despliega las carpetas y activa **Mostrar archivos ocultos** para ver su contenido. |
| El destino ya existe | Elige otro nombre para el RAR o una carpeta nueva para la extracción. |
| Se rechaza una ruta | Busca nombres duplicados al convertirlos a minúsculas, rutas absolutas, componentes vacíos, `.`, `..`, caracteres de control, dos puntos o barras invertidas en el nombre normalizado. |
| El CRC32 no coincide o el RAR está truncado | Verifica el original y vuelve a copiarlo si es posible. Si la entrada dañada es independiente, quizá puedas recuperar otros archivos. |
| El RAR pesa más que los originales | Los archivos pequeños o ya comprimidos pueden ahorrar muy poco espacio. Cada entrada también necesita una cabecera. |
| Se usa poca CPU al extraer | Los flujos clásicos y sólidos se leen en orden. Algunos bloques modernos también dependen de datos anteriores. |

## Referencias

Las referencias del proyecto incluyen la [descripción del formato de RARLAB](https://www.rarlab.com/technote.htm) y las notas independientes sobre [RAR clásico](https://github.com/bitplane/rar-research/blob/master/doc/RAR15_40_FORMAT_SPECIFICATION.md) y [RAR 5 y 7](https://github.com/bitplane/rar-research/blob/master/doc/RAR5_FORMAT_SPECIFICATION.md). Las pruebas de rendimiento opcionales usan la [herramienta de terminal RAR](https://www.rarlab.com/download.htm) con sus propias [condiciones](https://www.rarlab.com/license.htm).

## Licencia

Puedes elegir la **[licencia MIT](LICENSE-MIT) o la [licencia Apache 2.0](LICENSE-APACHE)** para usar el motor, la herramienta de terminal, la aplicación de macOS y la documentación de RARust. Ambas permiten el uso personal y comercial, la modificación y la redistribución. Al compartir copias, cumple las condiciones de la licencia que elijas y conserva los avisos que exija.

Las herramientas externas como `rar` y `bsdtar` se rigen por sus propias licencias.
