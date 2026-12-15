# Enlaces

Un enlace `transcriber://` abre la app con unos ajustes concretos. Se copia desde el botón de compartir de una transcripción,
«Copiar enlace con estos ajustes».

```
transcriber://open?source=media&media=https://ejemplo.com/episodio.mp3&t=120&view=timeline&lang=es
```

| Parámetro | Valores |
|---|---|
| `source` | `mic`, `app`, `tab`, `media` |
| `media` | Dirección `http` o `https` de un audio |
| `t` | Segundo donde empezar |
| `pace` | `ahead` (lo más rápido posible) o `live` (mientras se reproduce) |
| `lang` | Código de idioma, o `auto` |
| `style` | `verbatim` (literal) o `clean` (sin muletillas) |
| `speakers` | `1` o `0` |
| `model` | Id del catálogo, como `parakeet-ultra/Q8_0` |
| `device` | `gpu` o `cpu` |
| `view` | `script` o `timeline` |
| `wave`, `line` | `1` o `0`: onda sobre las palabras, palabras en una línea |
| `speed` | De `0.75` a `3` |
| `translate` | Código de idioma |

Un enlace nunca empieza a grabar ni contiene archivos de tu Mac. Si trae un audio, la app pregunta antes de descargarlo. Los
demás ajustes se aplican y quedan guardados.
