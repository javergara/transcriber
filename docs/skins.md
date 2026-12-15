# Crear una skin

¿Solo quieres cambiar colores y letra? No necesitas una skin: basta un **tema**, en un formato que ya usan otras apps.

| | Formato | Dónde hay más |
|---|---|---|
| Tema | JSON de gpui-kit | [Temas](https://github.com/longbridge/gpui-kit/tree/main/themes) y [su esquema](https://github.com/longbridge/gpui-kit/blob/main/.theme-schema.json) |
| Tema | YAML Base16 o Base24 | [tinted-theming/schemes](https://github.com/tinted-theming/schemes) |
| Skin | `skin.toml`, propio de Transcriber | Este documento |

## En cinco minutos

1. En Ajustes › Apariencia, pulsa «Nueva» y luego «skin.toml». También puedes crear la carpeta a mano en
   `~/Library/Application Support/Transcriber/skins/`.
2. Deja el archivo así y guárdalo. La app cambia sola:

```toml
id = "ana.mar"
name = "Mar"
version = "1.0.0"

[theme]
light_name = "Transcriber Light"
dark_name = "Tokyo Night"

[theme.custom.light]
"primary.background" = "#0b7285"

[ui]
sidebar_position = "right"
wave = "line"
```

Si te equivocas, la app conserva lo último que funcionaba, y Ajustes › Apariencia dice en qué línea está el error.

Las tres incluidas son buenos ejemplos: [Papel](../crates/app/assets/skins/transcriber.papel/skin.toml),
[Terminal](../crates/app/assets/skins/transcriber.terminal/skin.toml) y
[Alto contraste](../crates/app/assets/skins/transcriber.contraste/skin.toml).

## La carpeta

```
ana.mar/
  skin.toml
  themes/mar.json        temas propios, en cualquiera de los formatos de arriba
  icons/mic.svg          sustituye al icono de ese nombre
  fonts/MiLetra.otf      letras propias, .ttf u .otf
  images/fondo.jpg
  LICENSE
```

Solo `skin.toml` es obligatorio.

## Valores de `skin.toml`

El [esquema](skin.schema.json) permite que tu editor complete y revise los valores. Las skins que crea la app ya lo enlazan.

### Cabecera

| Clave | |
|---|---|
| `id` | Obligatoria. Minúsculas sin tilde, números, puntos y guiones. Conviene `tunombre.skin` |
| `name`, `version` | Obligatorias |
| `min_transcriber_version` | La versión más antigua con la que funciona |
| `author`, `description` | Se ven al añadirla |

### `[theme]`

| Clave | |
|---|---|
| `light_name`, `dark_name` | Temas de partida, por su nombre. Con uno solo, la app usa siempre ese modo |
| `[theme.custom]` | Cambios sobre el tema, para los dos modos |
| `[theme.custom.light]`, `[theme.custom.dark]` | Cambios para un modo. Se aplican al final |

En `custom` valen todos los colores de un tema de gpui-kit, y además `font.family`, `font.size` (12–18), `radius` (0–16), `radius.lg`
(0–24) y `shadow`. Los que más se notan:

| Color | Dónde |
|---|---|
| `background`, `foreground` | Fondo y texto |
| `muted.background`, `muted.foreground` | Paneles y texto secundario |
| `border` | Líneas y bordes |
| `primary.background`, `primary.foreground` | Botón principal y su texto |
| `accent.background` | Lo que señalas con el ratón |
| `list.active.background` | Lo elegido |
| `link` | Iconos y bordes destacados |
| `danger.background` | Grabar y borrar |
| `base.blue`, `.yellow`, `.green`, `.magenta`, `.red`, `.cyan` | Hablantes, si no los defines aparte |

### `[transcript]`

| Clave | |
|---|---|
| `font_family` | Letra de la transcripción |
| `speakers` | Lista de colores para los hablantes |

### `[ui]`

El primer valor es el habitual.

| Clave | Valores |
|---|---|
| `density` | `comfortable`, `compact`, `spacious` |
| `sidebar_position` | `left`, `right`. Los detalles van al otro lado |
| `player_position` | `bottom`, `top` |
| `home` | `cards`, `list` |
| `wave` | `bars`, `line`, `solid` |
| `speaker_label` | `name`, `pill`, `bar` |
| `background_image` | Un PNG o JPG de la carpeta |
| `background_opacity` | De 0 a 0.3 |

## Iconos

Son SVG de 24 × 24 y se dibujan de un solo color. Los nombres están en
[`crates/app/assets/icons`](../crates/app/assets/icons). No pueden referirse a otros archivos ni llevar imágenes, estilos o scripts.

## Lo que la app no te deja cambiar

- El aviso que pide permiso para grabar, y el lugar de la marca «Grabando» y su botón «Detener».
- La legibilidad: si un texto no contrasta con su fondo, se aclara u oscurece hasta que se lea.
- El tamaño de letra de la transcripción, las columnas y qué paneles están abiertos, que elige cada persona.

## Publicarla

Sube la carpeta a un repositorio público de GitHub. Cualquiera podrá instalarla escribiendo `usuario/repositorio`, o
`usuario/repositorio/carpeta` si hay varias. Para que la encuentren, ponle la etiqueta
[`transcriber-skin`](https://github.com/topics/transcriber-skin).

Incluye solo letras, imágenes e iconos que tengas permiso para repartir. Límites: 50 MB y 500 archivos. Los archivos que no son de una
skin no se instalan.

## De dónde salen estas convenciones

Los temas usan el formato de [gpui-kit](https://github.com/longbridge/gpui-kit), la biblioteca con la que está hecha la interfaz. Elegir
por nombre, retocar en `custom` y la forma de publicar siguen a [herdr](https://github.com/herdrdev/herdr).
