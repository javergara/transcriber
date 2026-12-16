# Pruebas

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --check
```

## Qué cubren

| Dónde | Qué prueba |
|---|---|
| `crates/core` | Modo en vivo, cortes, hablantes, maquetación, pausas y exportación |
| `crates/audio` | Remuestreo y el servidor de pestañas |
| `crates/engine` | Descargas, carpeta de modelos, catálogo, historial y podcasts |
| `crates/web/tests` | La página: claves, orígenes, sonido, texto y cierre de sesiones |
| `crates/api/tests` | El servidor entero: seguridad, rutas y MCP por HTTP y stdio |
| `crates/app/src/{themes,skins}.rs` | Formatos, errores con su línea y archivos hostiles |
| `crates/app/src/ui/theme.rs` | Que todo se lea en todos los temas |
| `crates/app/src/tests.rs` | Clics y teclado sobre una ventana simulada, incluido el aviso de grabación. Los principales se repiten con cada skin |
| `crates/translate/tests` | Traducción real; se salta si faltan los idiomas |

Algunas solo se ejecutan si se piden:

| Variable | Qué añade |
|---|---|
| `TRANSCRIBER_SCHEMES=<copia de tinted-theming/schemes>` | Leer y comprobar todos los esquemas publicados |
| `TRANSCRIBER_ONLINE=1` | Descargar temas de GitHub |
| `TRANSCRIBER_TIMES=1` | Medir cuánto tarda en dibujarse una hora de texto |
| `TRANSCRIBER_WRITE=1` | Regenerar `docs/skin.schema.json` |

No hay pruebas automáticas del micrófono, de la captura de apps ni de la extensión dentro de Chrome: hay que hacerlas a mano.

## Probar sin la interfaz

Los modelos se buscan en `TRANSCRIBER_HOME`, o en tu carpeta de datos si no la defines.

```sh
cargo run --release -p transcriber-engine --example download -- parakeet-ultra/Q8_0
cargo run --release -p transcriber-engine --example transcribe -- parakeet-ultra/Q8_0 audio.m4a ahead gpu es
```

| Ejemplo | Qué hace |
|---|---|
| `engine`: `download` | Descarga o importa un modelo y lo mide |
| `engine`: `transcribe` | Transcribe un archivo, en vivo o de una vez. Necesita también el modelo `voice` |
| `engine`: `folder` | Cambia la carpeta de modelos |
| `engine`: `podcast` | Busca un podcast |
| `engine`: `call` | Transcribe dos archivos como los dos lados de una llamada |
| `audio`: `apps` | Lista las fuentes disponibles |
| `audio`: `tab` | Envía un archivo a la app como si fuera la extensión |

## Capturas de la interfaz

Con la función `snapshot`, la app guarda una imagen de su ventana y se cierra:

```sh
cargo build --release -p transcriber --features snapshot
TRANSCRIBER_HOME=/tmp/prueba TRANSCRIBER_SNAPSHOT=captura.png target/release/transcriber audio.m4a
```

| Variable | Efecto |
|---|---|
| `TRANSCRIBER_OPEN=1` | Abre la transcripción más reciente |
| `TRANSCRIBER_SEARCH=texto` | Busca en la biblioteca |
| `TRANSCRIBER_SETTINGS=n` | Captura los ajustes en esa página, contando desde 0 |
| `TRANSCRIBER_SNAPSHOT_EDIT=1` | Con los ajustes en la página 1, abre el editor de la skin en uso |
| `TRANSCRIBER_SNAPSHOT_SIZE=800x520` | Tamaño de la ventana principal |
| `TRANSCRIBER_SNAPSHOT_TALL=1000` | Alto de la ventana de ajustes |
| `TRANSCRIBER_SNAPSHOT_DIALOG` | `podcast`, `delete` o `consent`: abre ese diálogo |
| `TRANSCRIBER_LISTEN=demo` | Muestra una grabación simulada; no escucha nada |
| `TRANSCRIBER_VOICE` | Con la anterior: `heard`, `out` o `denied`, como en una llamada |
| `TRANSCRIBER_INVITE=n` | Escribe n enlaces de la página, para probarla en un navegador |
| `TRANSCRIBER_LISTEN=n` | **Graba de verdad** el sonido del sistema y captura a los n segundos |
| `TRANSCRIBER_LISTEN=tab` | Espera una pestaña y captura al terminar |

`scripts/bundle.sh` compila sin esta función, así que la app final no la incluye.
