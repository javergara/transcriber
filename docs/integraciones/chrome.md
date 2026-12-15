# Capturar una pestaña de Chrome

macOS solo permite capturar una app entera. Para aislar una pestaña hace falta la extensión incluida. Funciona con Chrome 116
o posterior.

## Instalarla (una vez)

1. En Transcriber, crea una transcripción nueva, elige «Pestaña» y pulsa «Mostrar la carpeta».
2. En Chrome, abre `chrome://extensions` y activa el «Modo de desarrollador».
3. Arrastra allí la carpeta `extension`.

## Usarla

1. Con Transcriber abierto, ve a la pestaña que quieras.
2. Pulsa el icono de Transcriber y escribe el código de 8 cifras que muestra la app. Solo hace falta la primera vez.
3. Pulsa «Transcribir esta pestaña».

La pestaña se sigue oyendo. Para terminar, pulsa «Detener» en la app o en la extensión, o cierra la pestaña.

## Cómo se protege

El audio va directo de Chrome a la app, dentro de tu Mac, por `127.0.0.1:47813`. La app solo acepta a esta extensión y con el
código. La extensión captura una pestaña únicamente cuando lo pides.
