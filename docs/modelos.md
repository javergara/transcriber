# Modelos

Se gestionan en Ajustes › Modelos.

## Cuál elegir

| Si buscas… | Modelo |
|---|---|
| Empezar, con poco espacio y tiempos exactos | Cohere Transcribe 2 Nano |
| Precisión y tiempos exactos | Cohere Transcribe 2 |
| Velocidad en idiomas europeos | Parakeet Ultra |
| El menor error en español, o un idioma poco común | Whisper large-v3 |

## Catálogo

<!-- catálogo -->
| Modelo | Para qué | Idiomas | Tiempos | Error en español | Q8 | Q4 | Licencia |
|---|---|---|---|---|---|---|---|
| Cohere Transcribe 2 Nano | Ligero, con tiempos exactos por palabra | 14 | Exactos | 3,31 % | 528 MB | 335 MB | Apache-2.0 |
| Cohere Transcribe 2 | Preciso, con tiempos exactos por palabra | 14 | Exactos | 2,92 % | 2,35 GB | 1,40 GB | Apache-2.0 |
| Parakeet Ultra | Muy rápido y preciso en idiomas europeos | 25 | Por fragmentos | 3,06 % | 740 MB | 486 MB | CC-BY-4.0 |
| Whisper large-v3 | El más preciso en español, con 100 idiomas | 100 | Por frase | 2,70 % | 1,67 GB | 997 MB | Apache-2.0 |
| Whisper large-v3 turbo | Casi como large-v3, el doble de rápido | 100 | Por frase | 3,12 % | 886 MB | 536 MB | MIT |
| Parakeet TDT v3 | Muy rápido, para idiomas europeos | 25 | Por fragmentos | 3,65 % | 740 MB | 485 MB | CC-BY-4.0 |
| Qwen3-ASR 1.7B | Bueno en chino y otros 29 idiomas | 30 | Aproximados | 3,31 % | 2,19 GB | 1,32 GB | Apache-2.0 |
| Qwen3-ASR 0.6B | La versión pequeña de Qwen3-ASR | 30 | Aproximados | 4,88 % | 850 MB | 590 MB | Apache-2.0 |
| Nemotron 3.5 ASR | Rápido, con 28 idiomas | 28 | Por fragmentos | 6,30 % | 751 MB | 496 MB | OpenMDW-1.1 |
| Canary 1B v2 | Rápido y preciso en idiomas europeos | 25 | Aproximados | 3,10 % | 1,14 GB | 735 MB | CC-BY-4.0 |
| Voxtral Mini 3B | Grande, para 8 idiomas | 8 | Aproximados | 3,52 % | 5,00 GB | 2,98 GB | Apache-2.0 |
| Whisper small | Pequeño, con 99 idiomas | 99 | Por frase | 5,92 % | 270 MB | 172 MB | Apache-2.0 |
| Parakeet TDT v2 | Muy rápido, solo inglés | 1 | Por fragmentos | — | 730 MB | 475 MB | CC-BY-4.0 |
| Moonshine Base | Diminuto, solo inglés | 1 | Aproximados | — | 77 MB | — | MIT |
<!-- /catálogo -->

El error es el porcentaje de palabras mal reconocidas en FLEURS con la versión Q8, según transcribe.cpp. Q4 ocupa menos y es
casi igual de precisa.

## Tiempos por palabra

| Tipo | Qué significa |
|---|---|
| Exactos | El modelo sitúa cada palabra |
| Por fragmentos | Se reconstruyen a partir de trozos de palabra |
| Por frase | Cada palabra se coloca según su longitud dentro de la frase |
| Aproximados | El modelo no da tiempos; se reparten por el audio |

Los dos últimos empeoran el resaltado, los subtítulos y la separación de [hablantes](uso/hablantes.md).

## Añadir otros

Sirve cualquier modelo de voz en formato GGUF que entienda
[transcribe.cpp](https://github.com/handy-computer/transcribe.cpp) 0.6.

- **Desde un archivo:** pulsa «Archivo…» o arrastra el `.gguf` a la ventana. Se copia; el original no se toca.
- **Desde Hugging Face:** pega la dirección de un repositorio público y elige el archivo. Se comprueba su SHA-256.
- **A mano:** déjalo en la carpeta de modelos y reinicia la app.

Si el motor no lo entiende o no sirve para transcribir, la app lo rechaza y dice por qué. Añade solo archivos de fuentes en las
que confíes.

## Cambiar la carpeta

En Ajustes › Modelos, «Cambiar…». La app pregunta si llevar los modelos:

- **Mover:** cada copia se comprueba antes de borrar el original.
- **Dejarlos:** se quedan donde están, y la carpeta nueva empieza con los modelos que ya tenga.

Puede estar en un disco externo. Si lo desconectas, la app avisa y no descarga nada en otro sitio.
