# RARust 0.6.0 · Cómo funciona el motor

[English](engine.md) · [Volver al README](../README.es.md) · [Terminal y API de Rust](reference.es.md) · [Compilación y pruebas](development.es.md)

La aplicación de macOS usa el mismo ejecutable que la terminal. [`main.rs`](../src/main.rs) interpreta la petición y llama a la biblioteca de Rust que exporta [`lib.rs`](../src/lib.rs).

Tres conceptos ayudan a entender el diseño. Una **entrada** representa un archivo, una carpeta o un enlace simbólico. Un **bloque** es una porción de un archivo comprimido. El **diccionario** conserva los bytes recientes que el decodificador puede copiar. RARust crea archivos RAR no sólidos, de modo que el historial se reinicia al empezar cada archivo. Otros compresores pueden compartir ese historial entre varios archivos.

```text
Crear
  entradas -> validar nombres y reunir metadatos -> procesar cada archivo
              -> codificar bloques -> elegir compresión o copia directa -> escribir en orden

Leer
  RAR -> validar cabeceras y crear el índice
         |-- listar    -> devolver las entradas
         |-- verificar -> decodificar todo -> comprobar tamaños y CRC -> descartar
         '-- extraer   -> planificar la selección -> decodificar los datos necesarios
                          -> guardar los archivos elegidos -> restaurar enlaces admitidos
```

## De los bytes al archivo comprimido

[`collect` y `Source::append`](../src/write.rs) recorren el árbol de entrada, ordenan los hijos de cada carpeta y registran los tamaños antes de abrir un archivo de salida nuevo. Si encuentran un enlace dentro de una carpeta, guardan el texto de su destino sin copiar el contenido al que apunta. El motor rechaza los enlaces elegidos directamente como entrada de primer nivel.

El motor decide **cómo guardar cada archivo completo**. El método 0 conserva los bytes originales. El método 3 usa coincidencias de Lempel–Ziv (LZ) y códigos Huffman.

| Tamaño original | Decisión del motor |
| --- | --- |
| De 0 a 23 bytes | Guarda los datos directamente. |
| De 24 bytes a 256 KiB | Codifica un bloque en memoria. Solo lo conserva si ocupa menos que los datos originales. |
| Más de 256 KiB | Reserva la cabecera, codifica bloques sucesivos y suma los tamaños comprimidos. Después vuelve a la cabecera para completar el tamaño final, el método y el CRC. |

Por ejemplo, 1.000.000 de bytes producen tres bloques de entrada de 262.144 bytes y uno final de 213.568 bytes. Si la suma de los bloques codificados iguala o supera el tamaño original, el motor vuelve a leer el archivo, reemplaza los bloques por sus bytes originales y comprueba otra vez el tamaño y el CRC. Al cerrar el RAR, recorta los bytes sobrantes y sincroniza el archivo con el disco. Las cabeceras también ocupan espacio, así que un conjunto de archivos diminutos o ya comprimidos puede aumentar de tamaño.

### Un ejemplo de LZ paso a paso

Imagina los bytes ASCII `ABC` repetidos 1.000 veces, sin salto de línea al final. El codificador moderno puede representar esos 3.000 bytes con tres literales y una sola copia.

| Posición de entrada | Acción | Salida acumulada |
| --- | --- | --- |
| 0–2 | Emitir los bytes literales `A`, `B`, `C`. | `ABC` |
| 3 | Copiar 2.997 bytes desde una distancia de 3. | `ABCABCABC…` |

El origen y el destino de la copia se solapan. Cada byte que se acaba de producir queda disponible para la siguiente iteración. Así, un historial de tres bytes basta para reproducir el resto del archivo.

En una prueba con RARust 0.6.0, el archivo `sample.txt` de 3000 bytes produjo **26 bytes de datos comprimidos y un RAR 5 de 87 bytes**. Los 61 bytes adicionales corresponden a la firma y las cabeceras. El listado muestra el tamaño de los datos comprimidos y Finder muestra el tamaño del RAR completo. Este ejemplo usa una repetición deliberada para ilustrar el mecanismo. Con datos variados el resultado será distinto.

Para seguir el cálculo en [`encoder.rs`](../src/encoder.rs), busca `Recent::emit`. Para esta distancia corta, el codificador resta 2 a la longitud. La llamada `split(2995, 2)` devuelve el rango 41 y un resto de nueve bits con valor 435. El símbolo de comando es `262 + 41 = 303`. Para la distancia se usa `split(3 - 1, 1)`, que devuelve el rango 2 sin bits adicionales. El CRC32 del archivo reconstruido es `0xE6CF8FAA`.

### Cómo busca y codifica las coincidencias

1. **Buscar candidatos.** `chains` calcula un hash para cada grupo de tres bytes consecutivos. Cada posición enlaza con una anterior que comparte el mismo índice en la tabla. El codificador compara los bytes reales antes de aceptar la coincidencia.
2. **Elegir una coincidencia.** La búsqueda moderna considera hasta 32 candidatos y coincidencias de hasta 4.097 bytes. Su puntuación favorece las coincidencias largas y las distancias recientes. La [búsqueda clásica](../src/legacy_write/lz.rs) considera hasta 24 candidatos y limita las coincidencias a 257 bytes. Ante una coincidencia corta, ambos codificadores pueden emitir un literal si la posición siguiente ofrece otra mejor.
3. **Registrar símbolos.** Ambos codificadores recuerdan cuatro distancias recientes y la longitud de la última coincidencia. Hay comandos breves para las repeticiones. Las demás longitudes y distancias se expresan mediante un símbolo de rango y los bits restantes.
4. **Construir las tablas.** La codificación Huffman suele asignar menos bits a los símbolos más frecuentes. El codificador cuenta los símbolos y asigna códigos canónicos por orden de longitud y número de símbolo. Si el árbol queda demasiado profundo, reduce los pesos y lo reconstruye para limitar los códigos a 15 bits. Un alfabeto auxiliar de 20 símbolos codifica series de longitudes, incluidos los tramos largos de ceros.
5. **Escribir el bloque.** Primero se escriben las tablas y después los símbolos codificados y los bits adicionales. Cada bloque nuevo tiene su propia búsqueda de coincidencias y sus propias tablas. Eso permite trabajar en paralelo y limita el aprovechamiento de las repeticiones entre bloques.

## Los tres formatos de salida

La elección del formato afecta a las cabeceras del RAR y al flujo comprimido. El [escritor clásico](../src/legacy_write.rs) utiliza la misma implementación para RAR 3 y 4. RAR 5 y 7 comparten el [contenedor moderno](../src/format.rs). El campo de compresión de cada cabecera de archivo moderna identifica el algoritmo.

El motor escribe la firma, la cabecera principal, la cabecera de cada entrada seguida de sus datos y una cabecera de fin. Las carpetas carecen de datos propios. En archivos grandes de formato moderno se reserva espacio suficiente para representar el tamaño original en el campo del tamaño comprimido. Así se puede actualizar la cabecera definitiva sin mover los datos del archivo.

| Propiedad | RAR 3/4 | RAR 5 | RAR 7 |
| --- | --- | --- | --- |
| Firma hexadecimal | `52 61 72 21 1A 07 00` | `52 61 72 21 1A 07 01 00` | Igual que RAR 5 |
| Versión escrita | Versión de extracción 29 | Algoritmo 0 | Algoritmo 1 |
| Longitud de cabecera | Campo de 16 bits | Entero de longitud variable | Igual que RAR 5 |
| Control de cabecera | 16 bits bajos del CRC32 | CRC32 de la longitud codificada y los campos | Igual que RAR 5 |
| Alfabeto de distancias | 60 símbolos | 64 símbolos | 80 símbolos |
| Límite del bloque | Comando 256 y bits de control | Indicadores, número de bytes y bits válidos del último byte | Igual que RAR 5 |
| Destino de enlace Unix | Datos almacenados con CRC32 | Registro adicional de cabecera | Igual que RAR 5 |

Los tres formatos de salida usan un **diccionario de 256 KiB**. RAR 7 reserva 16 símbolos adicionales de distancia que este codificador deja sin usar. El lector también reconoce el indicador de compatibilidad de los flujos de versión 1 que usan la tabla de distancias más corta. Elegir un formato más reciente por sí solo no garantiza un RAR más pequeño.

## De la casilla a la orden de extracción

1. [Workspace](../macos/Workspace.swift) ejecuta el motor incluido en la aplicación mediante [Engine](../macos/Engine.swift) en una tarea en segundo plano. Al abrir un RAR usa `l` con el campo de atributo oculto activado.
2. [Listing](../macos/Listing.swift) ordena las rutas por sus bytes UTF-8 y añade una barra final a las claves de directorio. Las entradas de una misma carpeta ocupan así un intervalo contiguo. Puede mostrar una carpeta implícita aunque el RAR solo contenga sus hijos.
3. [ArchiveTree](../macos/ArchiveTree.swift) crea filas para las carpetas desplegadas. Marcar una carpeta selecciona todo su intervalo de índices, incluso los nombres ocultos en la vista previa. Desmarcar un hijo retira su intervalo y deja la casilla superior en estado parcial.
4. En la extracción parcial, Swift convierte los índices marcados en rutas exactas del RAR y las envía por una tubería a `x --selection-stdin`. Así evita el límite del sistema para la longitud de los argumentos. La extracción completa usa `x` sin opciones de selección.
5. [Progress](../macos/Progress.swift) interpreta los eventos del motor. La [vista de progreso](../macos/TransferView.swift) muestra el archivo actual, el tiempo transcurrido y la estimación restante. Reserva el último punto porcentual para la finalización.

## Índice y extracción selectiva

[`Archive::open`](../src/read.rs) comprueba la firma, elige el [lector clásico](../src/read/legacy.rs) o el moderno, verifica los controles de cabecera y comprueba que los datos declarados quepan en el RAR. Registra el nombre, la posición de los datos, los tamaños, el método, el diccionario y otros metadatos de cada entrada. Salta los datos de los archivos normales. Los enlaces clásicos requieren una lectura adicional porque su destino ocupa el área de datos.

Incluso para una extracción parcial hay que poder leer el índice completo. Por eso una cabecera dañada puede impedir abrir el RAR. En cambio, si el daño está en los datos de un archivo independiente que se ha omitido, puede pasar inadvertido hasta la verificación completa.

[`Plan::new`](../src/read/selection.rs) prepara dos conjuntos de entradas en el orden del RAR.

- **`selected`** contiene las entradas que se pidieron. Los nombres exactos identifican entradas individuales. La selección recursiva comprueba los antecesores en cada separador de ruta. Así, elegir `images` incluye `images/a.jpg` y deja fuera `images-old`.
- **`needed`** añade los archivos comprimidos anteriores que aportan el diccionario de un grupo sólido. Un recorrido hacia atrás sigue las dependencias hasta el principio de cada grupo necesario. Los archivos almacenados sin comprimir, las carpetas y los enlaces no actualizan el diccionario LZ.

Supongamos que `A` inicia un grupo, `B` y `C` lo continúan y `D` empieza otro. Al elegir solo `C`, el motor decodifica `A` y `B` descartando su salida, guarda `C` y salta `D`. El contador de progreso mide los archivos normales seleccionados. Por eso la reconstrucción del historial puede tardar un rato antes de que avance el contador.

## Descompresión, integridad y paralelismo

El [decodificador moderno](../src/decoder.rs) reconstruye las [tablas Huffman](../src/decoder/huffman.rs) y consulta una tabla de nueve bits para los códigos cortos. El [decodificador clásico](../src/legacy_decode.rs) interpreta su propia [representación de las tablas](../src/legacy_decode/tables.rs). Ambos copian bytes anteriores a través de un búfer circular. Las entradas que continúan un grupo sólido requieren el mismo tamaño de diccionario.

Los [filtros de salida](../src/decoder/filters.rs) transforman los bytes finales y conservan el historial que usarán las siguientes referencias LZ. El decodificador moderno admite Delta, x86 y ARM. El [lector clásico de filtros](../src/legacy_decode/filters.rs) reconoce firmas concretas de x86 y Delta y aplica transformaciones integradas. Rechaza los programas de filtro desconocidos.

Para algunos flujos clásicos que empiezan con PPMd, [`ppm::Reader`](../src/read/ppm.rs) llama a `/usr/bin/bsdtar -xOf -`. Durante una lectura parcial puede enviarle por una tubería un flujo temporal con las cabeceras y los datos de las entradas necesarias. RARust comprueba los tamaños y los CRC de los archivos devueltos y controla todas las rutas de destino. Algunas combinaciones de PPMd con otros métodos o grupos sólidos quedan fuera de la cobertura actual.

### Qué se ejecuta en paralelo

- [`parallel::ordered`](../src/parallel.rs) admite hasta el doble de trabajos pendientes que de hilos activos y recoge los resultados en orden de entrada. El modo automático usa el paralelismo disponible con un máximo de 32 hilos de trabajo.
- La compresión distribuye los bloques de archivos grandes o lotes de al menos cuatro entradas pequeñas consecutivas. El coordinador escribe los resultados en orden.
- La verificación y la extracción intentan decodificar en paralelo los archivos modernos de método 3 que superan los 256 KiB, con diccionario de 256 KiB y varios hilos disponibles. Si se necesita una entrada sólida, la decodificación se hace en serie.
- Cada tarea independiente exige tablas nuevas, tamaños de bloque previstos y ausencia de dependencias del historial o de filtros. Si el intento devuelve `Unsupported`, el lector vuelve al principio de la entrada y la procesa en serie. El [cálculo del progreso](../src/progress.rs) evita contar los mismos bytes dos veces. Una diferencia en el CRC final produce un error.

### Qué cubre la verificación

[`Checked`](../src/read.rs) cuenta los bytes decodificados y actualiza el [CRC-32/ISO-HDLC](../src/crc.rs) sobre la salida final. La verificación completa decodifica todos los archivos normales, descarta los datos generados y exige que cada archivo tenga CRC32. La extracción admite un archivo sin CRC32 y muestra un aviso. El listado solo comprueba el índice y los metadatos asociados a los enlaces. Una verificación satisfactoria confirma la coherencia con los datos que se registraron en el RAR. No permite saber si la copia original incluía todos los archivos previstos.

## Límites y comportamiento en disco

| Recurso | Límite de esta implementación |
| --- | --- |
| Entradas del RAR | 100.000 |
| Nombre de entrada | 4.096 bytes UTF-8 y 128 componentes de ruta |
| Destino de un enlace | 4.096 bytes UTF-8 |
| Suma de nombres y destinos de enlaces | 32 MiB |
| Diccionario de lectura | Hasta 4 MiB en el clásico y 8 GiB en el moderno. Se reserva memoria a medida que crece el historial. |
| Región de filtro | Hasta 256 KiB en el clásico y 4 MiB en el moderno |
| Extracción predeterminada en la aplicación y la terminal | 64 GiB de datos de archivos normales seleccionados. El historial sólido necesario que queda fuera de la selección se comprueba por separado con el mismo límite. |

[`paths.rs`](../src/paths.rs) valida los nombres relativos, rechaza las rutas que intentan salir del destino y los duplicados tras convertirlos a minúsculas, y crea archivos nuevos sin sobrescribir los existentes. La extracción crea primero las carpetas necesarias y los archivos normales. Después restaura los enlaces relativos que cumplen las reglas de ruta del motor. En macOS también se admite un enlace `bin/python3` validado a una de dos rutas conocidas del intérprete del sistema. Elegir solo un enlace puede dejarlo apuntando a un archivo ausente.

En Unix el motor solicita el modo `0600` para archivos y `0700` para carpetas. Recupera la hora de modificación de los archivos normales cuando está disponible. Los permisos originales no se conservan. Si la operación falla, RARust intenta eliminar el nuevo archivo parcial o la carpeta de extracción. Una interrupción del proceso puede dejar datos incompletos.

Esta implementación excluye los datos protegidos por contraseña, los volúmenes divididos, los ejecutables autoextraíbles y ciertas redirecciones. Las [pruebas de integración](../src/tests.rs) y las [pruebas de selección](../tests/seleccion.py) muestran ejemplos ejecutables de los casos admitidos y de los fallos previstos.
