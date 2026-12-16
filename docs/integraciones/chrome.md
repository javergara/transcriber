# Capturar una pestaña del navegador

macOS solo permite capturar una app entera. Para aislar una pestaña, Transcriber abre una página de tu propia Mac que usa la función
de Chrome para compartirla. **No hay que instalar nada.**

Funciona en Chrome, Edge, Brave y otros navegadores basados en Chrome. Safari y Firefox no comparten el audio de una pestaña.

## Con la página

1. En Transcriber, elige «Pestaña» y pulsa **«Abrir en Chrome»**. Para abrirla en otro perfil o navegador, pulsa «Copiar enlace» y
   pégalo allí. El enlace sirve una sola vez, durante 2 minutos.
2. En la página, pulsa **«Elegir una pestaña»**.
3. Chrome pregunta cuál. Elígela y deja activado «Compartir también el audio de la pestaña».

El texto aparece en la página y en la app, y se guarda en tu biblioteca. La pestaña se sigue oyendo.

- Para terminar, pulsa «Detener» en la página o en la app, deja de compartir desde Chrome, o cierra cualquiera de las dos pestañas.
- Deja la página abierta mientras transcribes. Puede estar en segundo plano.
- Chrome no dice el título de la pestaña, así que la transcripción se llama «Pestaña, 14:06». Puedes cambiarlo.
- Si la recargas, la página sigue teniendo acceso, pero la captura termina.

En Ajustes › Navegador se ven las páginas con acceso y se pueden cerrar.

## Tu voz en una llamada

Si estás en una Meet u otra llamada en el navegador, **también se incluye tu voz**, con la página y con la extensión. La página dice entonces
«Escuchando la pestaña y tu voz».

- Para dejarla fuera, pulsa «Quitar mi voz» en la página, o el botón del micrófono en la app. Solo la app puede volver a incluirla.
- Cuenta el micrófono de todo el navegador, no el de esa pestaña: si capturas un vídeo mientras tienes una llamada en otra, también se graba
  tu voz.
- Silenciarte en la llamada no siempre te silencia en Transcriber.

El resto, en [Llamadas](../uso/transcribir.md#llamadas).

## Si tu empresa administra el navegador

La página no es una extensión, así que no la afecta la lista de extensiones permitidas. Tu empresa puede limitarla de otras formas;
míralo en `chrome://policy`:

| Política | Efecto |
|---|---|
| `ScreenCaptureAllowed` desactivada | No se puede compartir ninguna pestaña |
| `ScreenCaptureAllowedByOrigins`, `TabCaptureAllowedByOrigins` y similares | Solo pueden hacerlo algunas webs |
| `URLBlocklist` | Puede impedir abrir `http://127.0.0.1:47815` |

En ese caso usa «App o sistema» con Chrome, o pide a TI que lo autorice. Ten en cuenta que las extensiones que instala tu empresa
pueden leer lo que muestra cualquier página, también esta. La página solo muestra lo que se transcribe desde ella, no tu biblioteca.

Antes de grabar una reunión, confirma que tu empresa lo permite y avisa a los participantes.

## Con la extensión

Es la otra forma, en «Otra forma: con la extensión». Aporta el título de la pestaña y se inicia desde el icono de Chrome. Necesita
Chrome 116 o posterior.

1. Pulsa «Mostrar la carpeta». En Chrome, abre `chrome://extensions`, activa el «Modo de desarrollador» y arrastra allí la carpeta.
2. Ve a la pestaña, pulsa el icono de Transcriber y escribe el código de 8 cifras. Solo hace falta la primera vez.
3. Pulsa «Transcribir esta pestaña».

## Cómo se protege

Todo ocurre dentro de tu Mac (`127.0.0.1`): ni internet ni tu red pueden conectarse.

- **La página (puerto 47815)** se enciende al abrirla por primera vez y se apaga al salir de la app o en Ajustes. El enlace lleva una
  clave de un solo uso que no viaja en la petición. Ninguna otra web puede usarla ni mostrarla dentro de otra página.
- **La extensión (puerto 47813)** se enciende solo si la usas, y exige el código.
- Chrome obliga a pedir también la imagen de la pestaña. Se descarta al momento y no se envía.
