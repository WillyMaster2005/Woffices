# ADR-0013 — Fondo Mica en Windows 11 (descartado)

**Estado:** Rechazada · **Fecha:** 2026-12-12

## Contexto

`AGENTS.md` §6 prohíbe el glassmorphism y los degradados decorativos. La regla
existe para que la biblioteca se lea bien durante horas: el cristal sobre una
lista de documentos reduce el contraste del texto y ensucia la lectura.

La pregunta era si existe un efecto de cristal posible en `egui`/`eframe`
(ADR-0001) y si mejora la apariencia sin tocar el texto ni la barra de título
nativa. Windows 11 ofrece **Mica**: DWM pinta un fondo detrás de la ventana,
sin coste de GPU para la app y sin cambiar el marco del sistema.

## Opciones evaluadas

1. **No hacer nada.** Válido, pero no permitía decidir con datos.
2. **Desenfoque propio del contenido.** Renderizar a textura y aplicar una
   pasada gaussiana a medida. Da cristal real, pero toca el camino del lector,
   añade coste por frame y no cabe en un experimento visual.
3. **Acrylic (Windows 10).** Más translúcido y más caro; se degrada al mover o
   redimensionar. Descartado.
4. **Tauri + web.** Daría el efecto con CSS, pero cambia el motor de UI y el
   producto (ADR-0001).
5. **Mica nativo con `window-vibrancy`.** Se implementó: ajuste
   `[ui] backdrop` con `opaque`/`mica`, ventana transparente, superficies
   grandes al 35 % de alfa y la barra de título nativa intacta.

## Resultado medido

Probado en Windows 11 (compilación 26300) con un PDF real, ventana de
1600 × 960 px y capturas en los dos temas.

| Punto | Sin Mica | Con Mica (alfa 90) |
| :--- | :--- | :--- |
| Lienzo oscuro (píxel) | 13, 14, 18 | 26, 26, 28 |
| Barra lateral oscura | 22, 24, 30 | 30, 32, 36 |
| Barra lateral clara | 255, 255, 255 | 255, 255, 255 |

La transparencia funcionaba: el fondo entraba en el resultado y el alfa cambiaba
el color final (con alfa 40 el lienzo ya subía a 30, 29, 27). Pero DWM entregaba
**un color plano**, no la textura de la pared: un gris oscuro en el tema oscuro
y blanco en el claro.

Con alfa 90 el tema oscuro se aclaraba de forma perceptible y el tema claro no
cambiaba nada. No aparecía la pared de escritorio detrás del texto, así que
tampoco había cristal que ver: era un aclarado uniforme.

Evidencia: `diseno/capturas/mica-oscuro.png` y `diseno/capturas/mica-claro.png`
(la segunda es indistinguible de la app sin Mica).

## Decisión

**Descartar Mica.** Se retiraron el ajuste `[ui] backdrop`, el alfa translúcido
de las superficies, la ventana transparente, el método `clear_color`
personalizado y la dependencia `window-vibrancy`. La app vuelve a dibujar
superficies opacas y a usar la barra de título del sistema sin tocar DWM.

## Consecuencias

- La apariencia no cambia y se mantiene el contrato de `AGENTS.md` §6: nada de
  cristal decorativo.
- Se evita una dependencia de plataforma y una ventana transparente que puede
  mostrar artefactos en GPU antiguas.
- El ADR y las capturas quedan como registro: si se replantea el efecto, no se
  repite el mismo camino.
- Para un cristal de verdad haría falta desenfoque propio con shaders, que no
  entra en el alcance del MVP.
