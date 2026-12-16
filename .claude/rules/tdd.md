# TDD en todo

**Todo feature y todo arreglo se hace 100 % con TDD.** Sin excepciones por tamaño o por prisa.

## El ciclo

1. **Rojo.** Escribe el test de lo que se quiere, ejecútalo y mira cómo falla por el motivo esperado.
2. **Verde.** Escribe el código mínimo para que pase.
3. **Limpieza.** Ordena el código con los tests en verde.

En un arreglo, el primer test reproduce el fallo. No escribas código de producción sin un test que falle y lo pida.

## Si un feature no tiene tests, se incluyen

- Antes de cambiar un feature sin tests, añade los que describen lo que hace hoy.
- Si encuentras otro sin tests, añádelos también, o dilo si se sale mucho de la tarea.
- Como ese código ya existe, comprueba que el test sirve: rompe a propósito lo que prueba, mira que falle y deshazlo.

## Cuándo está terminado

- Cada comportamiento nuevo tiene su test, también los errores y los límites.
- Pasan todos los tests, `clippy` y `fmt`.
- Ningún test se ha borrado, desactivado ni debilitado para que pase.
- La documentación está actualizada, como pide `CLAUDE.md`.

## Lo que depende del equipo

El micrófono, el audio de otras apps, los permisos de macOS y Chrome no se pueden probar solos. Separa la decisión del dispositivo,
pasándole los datos o una función, y prueba la decisión con audio de prueba. Lo que quede sin cubrir se comprueba a mano y se anota en
`docs/desarrollo/pruebas.md`.

**Ningún test abre el micrófono, graba la Mac ni hace sonar nada.** Tampoco usa los datos reales de quien lo ejecuta: cada uno trabaja en
su carpeta temporal, con `TRANSCRIBER_HOME`.
