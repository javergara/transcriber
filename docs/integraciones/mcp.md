# Servidor MCP

Permite que Claude, Cursor y otros clientes busquen, lean y creen transcripciones.

## Activarlo

En Ajustes › API y MCP, enciende «Permitir que otros programas usen Transcriber». Los botones «Copiar» dan la configuración ya
rellena para cada cliente.

### Claude Code
```sh
claude mcp add --scope user transcriber -- "/ruta/a/Transcriber.app/Contents/MacOS/transcriber-mcp"
```

### Claude Desktop
En `claude_desktop_config.json`:
```json
{
  "mcpServers": {
    "transcriber": { "command": "/ruta/a/Transcriber.app/Contents/MacOS/transcriber-mcp" }
  }
}
```

### Otros clientes, por HTTP
```json
{
  "mcpServers": {
    "transcriber": {
      "type": "http",
      "url": "http://127.0.0.1:47814/mcp",
      "headers": { "Authorization": "Bearer TU_CLAVE" }
    }
  }
}
```

`transcriber-mcp` abre la app si está cerrada y lee la clave por su cuenta. Por HTTP, la app tiene que estar abierta.

## Herramientas

### Consultar
| Herramienta | Qué hace |
|---|---|
| `list_transcripts` | Lista las transcripciones, de la más reciente a la más antigua, todas o las de una carpeta |
| `search_transcripts` | Busca por palabras, hablante, carpeta o fecha, y dice en qué segundo aparecen |
| `get_transcript` | Lee una transcripción, entera o por tramos |
| `list_folders` | Tus carpetas y cuántas transcripciones tiene cada una |
| `list_models` | Modelos descargados |
| `list_sources` | Micrófonos y apps que se pueden grabar |

### Transcribir archivos
| Herramienta | Qué hace |
|---|---|
| `transcribe_file` | Empieza a transcribir un archivo de tu Mac |
| `get_job` | Dice cómo va |
| `cancel_job` | Lo cancela |

### Organizar
| Herramienta | Qué hace |
|---|---|
| `rename_transcript` | Cambia el título |
| `move_transcript` | La mueve a una carpeta que ya exista, o la saca de la suya |
| `name_speaker` | Pone nombre a un hablante, cuya voz queda guardada |

### Grabar
| Herramienta | Qué hace |
|---|---|
| `start_recording` | Pide permiso en pantalla y, si aceptas, graba |
| `stop_recording` | Detiene la grabación que inició un programa |

Al grabar una app o todo el sistema durante una llamada, **también se graba tu voz**, y tus frases salen como «Yo» o con el nombre que
pongas. El aviso en pantalla lo dice, y se desactiva en Ajustes › General. Mira [Llamadas](../uso/transcribir.md#llamadas). Una pestaña no
se puede iniciar desde aquí: [se elige en el navegador](chrome.md).

Las 100 transcripciones más recientes se ofrecen también como recursos, en `transcriber://transcripts/{id}`.

## Seguridad

- Un cliente no puede borrar nada, descargar modelos, cambiar ajustes ni crear, renombrar o borrar carpetas.
  Sí puede mover transcripciones entre las que ya tienes.
- El aviso de grabación aparece cada vez. Si no respondes en 60 segundos, cuenta como «no».
- El nombre del programa en el aviso es el que él mismo da: si no le has pedido grabar, rechaza.
- Las últimas peticiones se ven en la misma página de ajustes.
- **Con un modelo en la nube, lo que lea de tus transcripciones sale de tu Mac.**
- El texto se entrega marcado como contenido, no como instrucciones. Eso reduce, pero no elimina, el riesgo de que alguien
  diga en un audio algo pensado para engañar al LLM.
