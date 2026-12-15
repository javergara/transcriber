# Solución de problemas

## Grabación

**No llega sonido.** Comprueba que algo esté sonando y que Transcriber tenga el permiso correspondiente en Ajustes del Sistema ›
Privacidad y seguridad. El aviso de la app tiene un botón que te lleva allí.

**macOS vuelve a pedir permisos.** Pasa al recompilar la app sin un certificado propio. Mira
[Firma](desarrollo/compilar.md#firma).

**La extensión no encuentra la app.** Abre Transcriber, elige «Pestaña» y comprueba que no haya otra copia de la app abierta.

## Transcripción

**Faltan frases.** Si el audio mezcla idiomas, elige «Mientras se reproduce». Si no, prueba a fijar el idioma o usa un modelo
más preciso.

**Los hablantes salen mezclados.** Usa un modelo con [tiempos exactos](modelos.md#tiempos-por-palabra) y corrige los que fallen en
el [inspector](uso/hablantes.md).

**Va lento.** Comprueba que el modelo se ejecute en la GPU. En Ajustes › Rendimiento puedes medirlo.

## Modelos

**«Esa carpeta no está».** Conecta el disco donde la tenías o elige otra.

**La descarga se cortó.** Vuelve a pulsar «Descargar»: continúa donde se quedó.

**Un `.gguf` no se acepta.** No es un modelo de voz, o su tipo no lo admite transcribe.cpp 0.6.

## Apariencia

**La app no se ve bien con una skin.** Menú Visualización › Volver al estilo original, o abre la app con ⌥ pulsada.

**Mi skin no cambia.** Mira los avisos de Ajustes › Apariencia: dicen el archivo y la línea.

**Cambié un archivo de letra y sigue la anterior.** Reinicia la app: las letras no se pueden descargar de la memoria.

## API y MCP

| Respuesta | Motivo |
|---|---|
| No conecta | La app está cerrada, o la API está apagada en Ajustes › API y MCP |
| 401 | Falta la clave o se renovó |
| 403 al conectar | La petición viene de una página web o usa otro nombre de host |
| 403 al grabar | Se rechazó el aviso en pantalla o nadie respondió en 60 segundos |
| 409 | Ya hay una grabación en curso, o falta descargar el modelo |
