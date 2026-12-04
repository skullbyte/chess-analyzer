# chess-analyzer

[English](README.md) | **Español**

[![ci](https://github.com/skullbyte/chess-analyzer/actions/workflows/ci.yml/badge.svg)](https://github.com/skullbyte/chess-analyzer/actions/workflows/ci.yml)

**Revisión de partidas de ajedrez gratis y privada.**
Escribe tu usuario de chess.com o de Lichess (o pega cualquier partida) y te
dice qué jugadas fueron brillantes, cuáles fueron errores y con qué precisión
jugó cada bando.

La app de escritorio usa el motor Stockfish completo en tu propio ordenador, y
hay una versión web para el móvil: sin cuenta, sin subir nada y sin límite diario.

Código abierto (MIT), sin código minificado y probado en cada cambio. Cómo comprobar lo que hace: [SECURITY.md](SECURITY.md) (en inglés).

> La interfaz está en inglés y en español (cámbiala arriba de la página).

![chess-analyzer revisando la Partida de la Ópera de Morphy: el sacrificio de dama Qb8+ sale como brillante](docs/img/demo-es.gif)

## Descargar

**[Descarga la última versión](../../releases/latest)** para Windows 10/11,
macOS (Apple Silicon) o Linux. Stockfish va incluido: no hay que instalar nada más.

**En el móvil o en cualquier navegador:** abre **[https://skullbyte.github.io/chess-analyzer/](https://skullbyte.github.io/chess-analyzer/)**.
El análisis se hace en tu dispositivo: gratis, sin límites y sin cuenta, y tus
partidas no se envían a ningún sitio para analizarlas. Internet se usa para
descargar tus partidas y, de los servidores de Lichess, las imágenes de las
piezas y los sonidos. Sin conexión, pegar un PGN y jugar contra el motor siguen
funcionando, con un set de piezas incluido y sin sonidos. Para tenerla como una
app, usa *Instalar app* del navegador (Android, Chrome/Edge en el ordenador) o
*Compartir → Añadir a pantalla de inicio* (iPhone).

<p align="center"><img src="docs/img/phone-es.png" width="300" alt="La versión web en un móvil: la Partida de la Ópera de Morphy, con 16.Qb8+ marcada como brillante debajo del tablero"></p>

> **Los instaladores todavía no están firmados.** Firmarlos requiere un
> certificado de pago o la aprobación de un programa gratuito para proyectos de
> código abierto (previsto), así que tu sistema avisa una vez:
>
> - **Windows:** "Windows protegió su PC" → *Más información* → *Ejecutar de todas formas*.
> - **macOS:** clic derecho en la app → *Abrir*.
>
> El aviso es por la firma que falta, no por nada que haga la app. Cada archivo
> lo compila GitHub a partir de este código, y puedes comprobarlo con los
> archivos `SHA256SUMS` de la página de la versión ([SECURITY.md](SECURITY.md)).

Más detalles abajo, en [Cómo empezar](#cómo-empezar).

## Por qué lo hice

Me cansé de que chess.com me diera una sola revisión de partida al día, y los
revisores gratis que hay por ahí no eran lo bastante potentes. Así que hice el
mío, como proyecto personal, y lo usé a diario durante un mes. Después lo adapté
para que cualquiera pueda usarlo: es gratis, no tiene límite y todo el código
está aquí para que lo leas.

---

## Qué hace

- **Importa tus partidas** de chess.com o Lichess con tu nombre de usuario, o
  desde cualquier PGN que pegues (PGN es el formato de texto estándar para
  partidas de ajedrez).
- **Analiza cada jugada** con Stockfish, el motor de ajedrez más fuerte del
  mundo, con varias copias a la vez (una por cada hilo del procesador). En un
  ordenador moderno una partida entera tarda segundos, no minutos. Elige
  *Rápido* (profundidad 20), *Preciso* (profundidad 22, la opción por defecto
  y más o menos lo que usa chess.com) o *Máximo* (profundidad 26). La misma
  partida recibe siempre la misma revisión.
- **Etiqueta cada jugada**: brillante, genial, mejor, excelente, buena,
  imprecisión, error, omisión, error grave, teoría o forzada (mira la tabla de abajo).
- **Muestra cómo jugó cada uno**: una precisión de 0 a 100, una barra de
  evaluación, una gráfica de toda la partida y la mejor jugada como flecha
  cuando jugaste otra cosa. Al final, un resumen con tu precisión en la
  apertura, el medio juego y el final, y los momentos clave de la partida.
- **Te dice el nombre de la apertura**, sacado de la base de datos de Lichess
  con más de 3.000 aperturas.
- **Te deja jugar contra Stockfish** con la dificultad que elijas. Cada jugada
  recibe su etiqueta un momento después de hacerla, y después puedes revisar la
  partida entera.

## Qué significa cada etiqueta

| Etiqueta | Significado |
|---|---|
| <img src="static/img/classifications/brilliant.svg" width="20" alt=""> Brillante | La mejor jugada o casi, y entrega material a propósito (al menos una pieza por un peón) sin dejar de estar al menos igualado. En una posición ya ganada solo cuenta si es la jugada del motor o fuerza jaque mate. |
| <img src="static/img/classifications/critical.svg" width="20" alt=""> Genial | La única jugada buena. Todas las demás eran mucho peores. |
| <img src="static/img/classifications/best.svg" width="20" alt=""> Mejor | La jugada que elegiría el motor, o una igual de buena. |
| <img src="static/img/classifications/excellent.svg" width="20" alt=""> Excelente | Casi tan buena como la mejor. |
| <img src="static/img/classifications/okay.svg" width="20" alt=""> Buena | Una jugada razonable que pierde un poco. |
| <img src="static/img/classifications/inaccuracy.svg" width="20" alt=""> Imprecisión | Pierde una parte notable de tus opciones. |
| <img src="static/img/classifications/mistake.svg" width="20" alt=""> Error | Pierde una gran parte de tus opciones. |
| <img src="static/img/classifications/miss.svg" width="20" alt=""> Omisión | Dejas escapar una victoria: tu rival acaba de cometer un error grande y no lo castigas, o tenías un mate forzado y lo dejas pasar. |
| <img src="static/img/classifications/blunder.svg" width="20" alt=""> Error grave | Tira la partida, o deja que el rival fuerce el mate cuando lo podías evitar, aunque la posición ya estuviera perdida (perder más rápido es peor). |
| <img src="static/img/classifications/theory.svg" width="20" alt=""> Teoría | Una jugada de apertura conocida. |
| <img src="static/img/classifications/forced.svg" width="20" alt=""> Forzada | La única jugada legal. |

## Cómo se juzga una jugada

Cada posición tiene una **probabilidad de ganar** entre 0 y 100 %, calculada a
partir de la evaluación de Stockfish (es la misma curva que usa Lichess).
Una jugada se juzga por cuánta de esa probabilidad tira:

| Probabilidad perdida | Etiqueta |
|---|---|
| nada (o la jugada del motor) | Mejor |
| menos de 2 puntos | Excelente |
| de 2 a 5 | Buena |
| de 5 a 10 | Imprecisión |
| de 10 a 20 | Error |
| 20 o más | Error grave |

Son los mismos límites que publica chess.com para su Game Review.

*Ejemplo:* tienes un 60 % de opciones de ganar, juegas una jugada y ahora solo
tienes un 45 %. Has perdido 15 puntos, así que la jugada es un **error**.

Ir muy por delante cambia menos de lo que parece: pasar de +10 a +8 te sigue
dejando totalmente ganado, así que no se castiga como la misma caída en una
posición igualada.

## Pruebas de rendimiento

![Jugadas brillantes encontradas: chess-analyzer 52 de 100, WintrChess 45 de 100](docs/img/bench-brilliant.svg)

![Tiempo para revisar una partida: chess-analyzer 7,8 s a profundidad 20 y 15,6 s a profundidad 22, WintrChess 25 s a profundidad 20](docs/img/bench-speed.svg)

- **Jugadas brillantes:** la [prueba de Chessigma](https://www.chessigma.com/benchmarks/brilliant)
  toma 100 jugadas que chess.com marcó como brillantes. chess-analyzer
  encuentra 52 a su profundidad por defecto (22), WintrChess 45. (Chessigma dice que su analizador encuentra 93;
  es su propio dato y su código es cerrado, así que no lo hemos podido comprobar.)
  Antes de la v0.1.3 eran 61: ahora un sacrificio tiene que mantenerse en la
  mejor línea de Stockfish, así que una pieza que el rival toma y Stockfish
  recupera enseguida cuenta como un cambio, aunque chess.com la siga llamando
  brillante. En 50 partidas públicas de Lichess (4637 jugadas) eso quitó 9 de
  45 brillantes, casi todas cambios normales.
- **Sacrificios famosos:** en 8 partidas clásicas (Morphy, Anderssen, Réti,
  Fischer, Kasparov…), 8 de 13 sacrificios famosos salen como brillantes. Los
  otros 5 son jugadas que Stockfish a profundidad 20 no ve como la mejor ni
  ganadora, o que recuperan el material enseguida.
- **Misma etiqueta que chess.com:** en 717 jugadas de 8 partidas reales
  revisadas por chess.com, chess-analyzer pone la misma etiqueta el 66 % de las
  veces. La mayoría de diferencias son de un solo escalón (Mejor frente a
  Excelente), porque dos motores nunca ven una posición exactamente igual.
- **Brillantes falsas:** 1 en esas 717 jugadas (medido con la v0.1.2).
- **Velocidad:** cada hilo del procesador analiza su propia posición, así que
  la partida entera se hace a la vez. Revisar la misma partida da siempre el
  mismo resultado: cada motor busca con un solo hilo, y una búsqueda muy larga
  se para tras un número fijo de posiciones, no tras un tiempo (comprobado: dos
  pasadas completas del benchmark, idénticas).

## Cómo empezar

### Opción 1: descargar la app (sin instalar nada más)

Ve a la página de [Releases](../../releases) y descarga el archivo para tu
sistema. Stockfish ya viene dentro.

- **Windows**: `chess-analyzer_x.y.z_x64-setup.exe`. Ábrelo para instalar y luego
  abre *chess-analyzer* desde el menú Inicio.
- **macOS** (Apple Silicon): `chess-analyzer_x.y.z_aarch64.dmg`. Arrastra la app a
  *Aplicaciones*.
- **Linux**: `chess-analyzer_x.y.z_amd64.AppImage` funciona en cualquier
  distribución: hazlo ejecutable (`chmod +x chess-analyzer_*.AppImage`) y
  ábrelo. En Debian o Ubuntu puedes instalar el `.deb` en su lugar.

La primera vez, Windows y macOS avisan una vez porque la app todavía no está
firmada ([qué pulsar](#descargar)). La app se abre en su propia ventana y no
abre ningún puerto de red.

### Opción 2: compilarlo tú

Necesitas [Rust](https://rustup.rs) y
[Stockfish](https://stockfishchess.org/download/) (el programa `stockfish`
tiene que estar en tu `PATH`, es decir, que tu terminal pueda ejecutarlo
escribiendo `stockfish`).

```sh
git clone https://github.com/skullbyte/chess-analyzer
cd chess-analyzer
cargo build --release
./target/release/chess-analyzer serve
```

Después abre <http://127.0.0.1:8080>.

### Modo terminal

También puedes revisar partidas sin el navegador:

```sh
chess-analyzer chesscom <usuario>         # tus últimas 5 partidas de chess.com
chess-analyzer lichess <usuario>          # tus últimas 5 partidas de Lichess
chess-analyzer pgn mi-partida.pgn         # una partida desde un archivo
chess-analyzer chesscom <usuario> 24      # más profundo: busca hasta profundidad 24
```

## Ajustes

Elige cuánto de tu ordenador puede usar el análisis, en el menú al lado de la
profundidad:

| Opción | Usa | Ideal para |
|---|---|---|
| Ligero | 2 hilos del procesador, unos 0,6 GB de memoria | portátiles antiguos, o si estás jugando a otra cosa a la vez |
| Equilibrado (por defecto) | tres cuartas partes de los hilos, hasta 4 GB | la mayoría de ordenadores: rápido y el ordenador sigue fluido |
| Máximo | todos los hilos, unos 0,3 GB cada uno | la revisión más rápida cuando no estás haciendo nada más |

El análisis siempre funciona con prioridad baja, así que lo que estés haciendo
recibe el procesador primero.

La opción *Equilibrado* se puede cambiar con variables de entorno, definidas
antes de abrir la app:

| Variable | Qué hace | Por defecto |
|---|---|---|
| `ANALYSIS_THREADS` | Cuántos hilos del procesador puede usar Stockfish | tres cuartas partes |
| `ANALYSIS_MEMORY_MB` | Memoria que pueden usar entre todos los motores Stockfish, en MB (cada uno ocupa unos 300) | 4096 |
| `ANALYSIS_NICE` | Prioridad: 0 = normal, hasta 19 = la más baja | 10 |

Por ejemplo, `ANALYSIS_THREADS=8 chess-analyzer serve`.

## Limitaciones conocidas

- **Todavía sin firmar** en Windows y macOS (mira [Descargar](#descargar)).
- **La versión web usa un Stockfish más pequeño** (Stockfish.js "lite", un hilo
  por motor): más débil y más lento que el de la app de escritorio, así que sus
  evaluaciones, y a veces sus etiquetas, pueden variar un poco, y una revisión
  tarda más, sobre todo en el móvil. Para ir rápida analiza a profundidad 18
  por defecto (20 o 22 en ⚙, más lentas). Las reglas que convierten evaluaciones en
  etiquetas son el mismo código Rust, comprobado contra el de escritorio en cada
  partida de prueba.
- **macOS: solo Apple Silicon** (M1 en adelante). En un Mac con Intel puedes
  [compilarlo tú](#opción-2-compilarlo-tú).
- **Las etiquetas se parecen a las de chess.com, pero no son idénticas:** la misma
  etiqueta en el 66 % de las jugadas de nuestra prueba, y casi todas las demás a
  un paso (mira [Pruebas de rendimiento](#pruebas-de-rendimiento)).
- **Cargar partidas por usuario necesita internet**; analizarlas no.

## Privacidad

- La versión web funciona entera en tu navegador: tus partidas y sus
  revisiones nunca salen de tu dispositivo.
- La app de escritorio no abre ningún puerto de red. La versión de navegador
  (`chess-analyzer serve`) solo escucha en tu propio ordenador (`127.0.0.1`),
  así que nadie más en tu red puede abrirla.
- Solo se conecta a internet para descargar tus partidas desde las APIs
  públicas de chess.com y Lichess, y tu navegador carga las piezas y los
  sonidos desde Lichess. No se sube nada a ningún sitio.

## Créditos

- [Stockfish](https://stockfishchess.org), el motor de ajedrez
  (GPL-3.0, funciona como un programa aparte).
- [Stockfish.js](https://github.com/nmrugg/stockfish.js) de Nathan Rugg y
  Chess.com, el Stockfish de la versión web (GPL-3.0, se descarga al construir
  la web y su licencia va incluida).
- [Lichess](https://lichess.org), por ser increíble y abierto:
  los nombres de las aperturas ([lichess-org/chess-openings](https://github.com/lichess-org/chess-openings), CC0),
  la curva de probabilidad de ganar y el método de precisión.
- Las piezas: tu navegador las carga desde Lichess; no vienen dentro de la app.
  Por defecto, el set de Colin M.L. Burnett (GPL-2.0+); en Ajustes puedes elegir
  otros sets libres que aloja Lichess (Merida, Chessnut, Fantasy, Celtic,
  Spatial, Mpchess, Pixel, Shapes, Mono; autores y licencias en el
  [COPYING.md](https://github.com/lichess-org/lila/blob/master/COPYING.md) de Lichess). Sin internet la app
  muestra [Chessnut](https://github.com/LexLuengas/chessnut-pieces) de Alexis
  Luengas (Apache-2.0, licencia en `static/img/pieces/`).
- Hecho con [Rust](https://www.rust-lang.org),
  [axum](https://github.com/tokio-rs/axum) y
  [shakmaty](https://github.com/niklasf/shakmaty).

chess-analyzer es un proyecto independiente y no está afiliado a chess.com
ni a Lichess.

## Licencia

[MIT](LICENSE): puedes usar, cambiar, compartir e incluso vender este código,
siempre que mantengas el aviso de copyright. Se ofrece sin ninguna garantía.
