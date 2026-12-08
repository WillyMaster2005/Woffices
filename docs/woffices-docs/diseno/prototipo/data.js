/* Woffices Docs — datos de demostración del prototipo.
   No hay red ni backend: todo se resuelve en memoria del navegador. */
(() => {
  'use strict';

  const TINTS = {
    ocre:    { label: 'Ocre',    paper: '#f4ecd9', spine: '#a97b3f', mark: '#8a5a2b' },
    salvia:  { label: 'Salvia',  paper: '#eef1e6', spine: '#6f8561', mark: '#5f7355' },
    pizarra: { label: 'Pizarra', paper: '#eaeff3', spine: '#5a7892', mark: '#46647c' },
    arcilla: { label: 'Arcilla', paper: '#f5e9e2', spine: '#b06f57', mark: '#8e4f39' },
    ciruela: { label: 'Ciruela', paper: '#f2eaf0', spine: '#8a6178', mark: '#7c5268' },
    arena:   { label: 'Arena',   paper: '#f3eddf', spine: '#a3915f', mark: '#8a7a4e' }
  };

  const TAG_COLORS = {
    informes: 'ocre', legales: 'pizarra', facturas: 'arcilla',
    apuntes: 'salvia', estudios: 'ciruela', guías: 'arena',
    recetas: 'arcilla', novela: 'ciruela', diseño: 'pizarra',
    salud: 'arena', campo: 'salvia', viajes: 'arcilla',
    '2025': 'ocre', '2026': 'pizarra', obra: 'arcilla',
    universidad: 'salvia', manuales: 'pizarra'
  };

  const STATUS = {
    indexed:  { label: 'Indexado',           tone: 'success' },
    indexing: { label: 'Extrayendo texto',   tone: 'warning' },
    failed:   { label: 'No se pudo leer',    tone: 'danger'  },
    missing:  { label: 'Archivo no encontrado', tone: 'danger' },
    notext:   { label: 'Sin texto reconocible', tone: 'warning' }
  };

  const KIND_META = {
    informe:   { label: 'Informe',   kicker: 'MEMORIA INSTITUCIONAL', template: 'informe' },
    contrato:  { label: 'Contrato',  kicker: 'DOCUMENTO JURÍDICO',    template: 'contrato' },
    manual:    { label: 'Manual',    kicker: 'MANUAL TÉCNICO',        template: 'manual' },
    academico: { label: 'Académico', kicker: 'TRABAJO DE INVESTIGACIÓN', template: 'academico' },
    factura:   { label: 'Factura',   kicker: 'DOCUMENTO FISCAL',      template: 'factura' },
    novela:    { label: 'Libro',     kicker: 'LITERATURA',            template: 'novela' },
    plano:     { label: 'Plano',     kicker: 'CARTOGRAFÍA',           template: 'plano' },
    guia:      { label: 'Guía',      kicker: 'GUÍA DE CAMPO',         template: 'manual' },
    recetario: { label: 'Recetario', kicker: 'COCINA DE TEMPORADA',   template: 'novela' },
    catalogo:  { label: 'Catálogo',  kicker: 'SELECCIÓN EDITORIAL',   template: 'informe' }
  };

  const READER_KIND = {
    informe: {
      h2a: 'Carta de la dirección', h2b: 'Programas y territorio',
      p2: 'La entidad ha cerrado el ejercicio con un equilibrio presupuestario ajustado, gracias a una contención del gasto estructural y al compromiso de los equipos. Los programas de acompañamiento han llegado a cuarenta y dos municipios, frente a los treinta y uno del año anterior.',
      p3: 'El trabajo en el territorio se organiza en tres líneas: vivienda, formación y cuidados. Cada línea cuenta con un equipo de referencia y un sistema de evaluación compartido con las entidades locales. La coordinación mensual ha permitido detectar antes las necesidades y reasignar recursos con agilidad.',
      pull: 'No se trata solo de llegar antes, sino de quedarse el tiempo necesario para que el cambio sea posible.',
      p4: 'De cara a 2026, el plan de actuación prioriza la consolidación de los equipos locales, la mejora de la accesibilidad de los servicios y la publicación de datos abiertos sobre el impacto de los programas.',
      note: 'Documento aprobado por el patronato el 14 de marzo de 2026.'
    },
    contrato: {
      h2a: 'Partes y objeto', h2b: 'Duración y condiciones',
      p2: 'Las partes se reconocen capacidad legal suficiente para formalizar el presente contrato y manifiestan su voluntad de obligarse conforme a las cláusulas que siguen. El objeto del contrato es el arrendamiento de la vivienda descrita en el anexo I, destinada a uso residencial permanente.',
      p3: 'La renta se abonará dentro de los cinco primeros días de cada mes mediante transferencia bancaria. Las partes acuerdan actualizar la renta conforme al índice de referencia aplicable, previa comunicación escrita con un mes de antelación.',
      pull: 'Toda modificación del presente contrato requerirá acuerdo escrito de las partes.',
      p4: 'El arrendatario se compromete a conservar la vivienda en buen estado, a no realizar obras sin autorización y a comunicar cualquier incidencia que afecte a la habitabilidad. El arrendador garantiza la disponibilidad del inmueble y el mantenimiento de las instalaciones comunes.',
      note: 'Firmado en Madrid, a 21 de noviembre de 2026. Documento de ejemplo sin validez jurídica.'
    },
    manual: {
      h2a: 'Antes de empezar', h2b: 'Puesta en marcha',
      p2: 'Antes de manipular cualquier componente, desconecte la alimentación y espere a que el sistema se despresurice por completo. Utilice guantes y gafas de protección cuando trabaje con fluidos a presión o con componentes calientes.',
      p3: 'Compruebe la presión del circuito y purgue el aire acumulado siguiendo el orden indicado en la figura 2. Abra lentamente la válvula de entrada y observe el manómetro durante al menos cinco minutos antes de poner en marcha la bomba.',
      pull: 'Si detecta una fuga, detenga la instalación y cierre la válvula general antes de continuar.',
      p4: 'El mantenimiento preventivo debe realizarse cada seis meses: revisar juntas, limpiar los filtros y verificar el tarado de las válvulas de seguridad. Anote cada intervención en el registro de mantenimiento del equipo.',
      note: 'Conserve este manual junto al equipo para futuras revisiones.'
    },
    academico: {
      h2a: 'Resumen', h2b: 'Método y resultados',
      p2: 'El estudio parte de una muestra de 148 participantes adultos y combina tareas de comprensión lectora con medidas de memoria de trabajo verbal y visoespacial. Se controlaron variables como edad, nivel educativo y familiaridad con el género textual.',
      p3: 'Los resultados sugieren una relación significativa entre la capacidad de memoria de trabajo y la comprensión de estructuras sintácticas complejas. La relación se mantiene después de ajustar por velocidad de procesamiento y vocabulario.',
      pull: 'La memoria de trabajo no explica por sí sola la diferencia; interactúa con la familiaridad del material.',
      p4: 'Las limitaciones del estudio incluyen el tamaño de la muestra y el carácter transversal del diseño. Futuras investigaciones deberían incorporar medidas longitudinales y tareas ecológicas de lectura.',
      note: 'Palabras clave: memoria de trabajo, sintaxis, comprensión, adultos jóvenes.'
    },
    factura: {
      h2a: 'Detalle de servicios', h2b: 'Condiciones de pago',
      p2: 'Los servicios detallados se han prestado entre el 1 y el 30 de septiembre de 2026, conforme al encargo aceptado por ambas partes. Se incluye la dirección de arte, la maquetación editorial y la preparación de archivos para imprenta.',
      p3: 'El pago se realizará mediante transferencia bancaria en un plazo de treinta días desde la fecha de emisión. Cualquier observación sobre la factura deberá comunicarse por escrito antes del vencimiento.',
      pull: 'Base imponible 1.024,79 € · IVA 21 % 215,21 € · Total 1.240,00 €.',
      p4: 'Gracias por confiar en el estudio. Conservamos los archivos finales durante doce meses por si necesita una reimpresión o una adaptación.',
      note: 'Factura emitida conforme al Real Decreto 1619/2012. Documento de ejemplo.'
    },
    novela: {
      h2a: 'Capítulo primero', h2b: 'La casa',
      p2: 'La casa se alzaba al final de un camino que no aparecía en los mapas. Tenía las ventanas altas y estrechas, como si alguien hubiera querido que la luz entrara con cuidado. Marta llegó al atardecer, con una maleta pequeña y la dirección escrita en el reverso de una fotografía.',
      p3: 'Dejó la maleta junto a la puerta y escuchó. No había relojes, ni nevera, ni vecinos. Solo el ruido del viento entre los árboles y, de vez en cuando, el crujido de una madera que se acomodaba al frío. La casa olía a cera y a papel antiguo.',
      pull: 'Los espejos no repetían la habitación: repetían una habitación anterior.',
      p4: 'Aquella noche, el pasillo parecía más largo. Marta contó las puertas dos veces y las dos veces obtuvo un número distinto. Decidió no volver a contarlas y se quedó dormida con la luz encendida, escuchando el silencio como quien escucha una conversación lejana.',
      note: 'Fragmento del capítulo primero. Edición de ejemplo.'
    },
    plano: {
      h2a: 'Unidades y estructura', h2b: 'Lectura del mapa',
      p2: 'La hoja recoge las unidades litológicas principales de la sierra, con especial atención a los afloramientos de calizas y pizarras. Las fallas se representan con trazo discontinuo y las zonas de alteración con trama puntual.',
      p3: 'Las curvas de nivel permiten interpretar la pendiente y los cambios de cota. Los puntos de interés geológico se numeran y se describen en el reverso de la hoja, junto con las coordenadas de referencia.',
      pull: 'Escala 1:25.000. Equidistancia de curvas de nivel: 10 m.',
      p4: 'Esta cartografía es una muestra de demostración y no debe utilizarse para navegación ni para trabajos de campo sin verificación previa sobre el terreno.',
      note: 'Cartografía de ejemplo. No apta para navegación.'
    },
    guia: {
      h2a: 'Cómo usar esta guía', h2b: 'Observación responsable',
      p2: 'Las especies se agrupan por hábitat para facilitar la identificación en el campo. Cada ficha incluye una descripción breve, las claves de reconocimiento y una nota sobre la época de presencia más probable.',
      p3: 'Observe a distancia y evite acercarse a nidos o madrigueras. Si el animal modifica su comportamiento por su presencia, retroceda: la observación responsable empieza por no interferir.',
      pull: 'La mejor identificación es la que no altera el comportamiento del animal.',
      p4: 'Las fichas incluyen recomendaciones para registrar avistamientos y compartirlos con las plataformas de ciencia ciudadana. Anote siempre la fecha, la localidad y el número de individuos observados.',
      note: 'Guía de campo de ejemplo. Ilustraciones no incluidas en el prototipo.'
    },
    recetario: {
      h2a: 'Antes de cocinar', h2b: 'Conservación',
      p2: 'Las recetas están pensadas para los meses fríos y para una despensa sencilla. Conviene pesar los ingredientes y preparar la mise en place antes de encender el fuego: la cocina de temporada pide tiempo, no prisas.',
      p3: 'Los guisos mejoran si se dejan reposar de un día para otro. Las masas fermentadas necesitan una temperatura estable y paciencia; el horno siempre tiene la última palabra sobre el tiempo de cocción.',
      pull: 'El tiempo de cocción es una orientación: el horno siempre tiene la última palabra.',
      p4: 'Las conservas deben esterilizarse correctamente y guardarse en un lugar fresco y oscuro. Etiquete cada tarro con la fecha de elaboración y consúmalo antes de un año.',
      note: 'Recetario de ejemplo. Ajuste tiempos y temperaturas según su horno.'
    },
    catalogo: {
      h2a: 'Criterios de selección', h2b: 'Licencias y uso',
      p2: 'Cada familia se presenta con una muestra de sus pesos y estilos, una nota sobre legibilidad y una recomendación de uso editorial. La selección prioriza fuentes con licencia libre y buen rendimiento en pantalla y en impresión.',
      p3: 'Las licencias se indican en cada ficha. Algunas fuentes permiten uso comercial sin coste; otras requieren atribución o tienen restricciones para determinados productos. Verifique siempre la licencia antes de distribuir un trabajo.',
      pull: 'Una tipografía no es un adorno: es la voz del texto.',
      p4: 'La selección se revisa cada año. Si detecta una fuente que debería estar en el catálogo, envíe una propuesta con la licencia y una muestra de uso real.',
      note: 'Catálogo de ejemplo. Las fuentes no se distribuyen con el prototipo.'
    }
  };

  const DOCS = [
    {
      id: 'd01', title: 'Informe anual 2025', author: 'Fundación Altamar', kind: 'informe',
      pages: 128, bytes: 8800000, modified: '2026-11-28', added: '2026-11-28',
      path: 'C:\\Users\\Marta\\Documentos\\Altamar\\informe-anual-2025.pdf',
      tags: ['informes', '2025'], status: 'indexed', favorite: true, progress: 0.62, tint: 'ocre',
      excerpt: 'El trabajo de la fundación se ha centrado este año en acompañar a las comunidades rurales en su transición hacia una economía más justa y sostenible.'
    },
    {
      id: 'd02', title: 'Contrato de arrendamiento', author: 'Calle Serrano 41', kind: 'contrato',
      pages: 14, bytes: 900000, modified: '2026-11-21', added: '2026-09-03',
      path: 'C:\\Users\\Marta\\Documentos\\Legal\\contrato-serrano-41.pdf',
      tags: ['legales'], status: 'indexed', favorite: false, progress: 0, tint: 'pizarra',
      excerpt: 'La vivienda situada en la calle Serrano 41 se arrienda para uso residencial, con una duración de tres años y una renta mensual de mil doscientos euros.'
    },
    {
      id: 'd03', title: 'Guía de campo: aves del Mediterráneo', author: 'Sociedad Ornitológica', kind: 'guia',
      pages: 312, bytes: 42000000, modified: '2026-11-16', added: '2026-08-12',
      path: 'C:\\Users\\Marta\\Documentos\\Campo\\aves-mediterraneo.pdf',
      tags: ['guías', 'campo'], status: 'indexed', favorite: false, progress: 0.08, tint: 'salvia',
      excerpt: 'Esta guía reúne las especies más comunes del litoral mediterráneo, con claves de identificación, hábitats y recomendaciones para la observación responsable.'
    },
    {
      id: 'd04', title: 'Apuntes de termodinámica', author: 'Universidad de Oviedo', kind: 'academico',
      pages: 96, bytes: 5200000, modified: '2026-11-09', added: '2026-09-21',
      path: 'C:\\Users\\Marta\\Documentos\\Universidad\\termodinamica-apuntes.pdf',
      tags: ['apuntes', 'universidad'], status: 'indexed', favorite: false, progress: 0.18, tint: 'arcilla',
      excerpt: 'Los apuntes recorren los principios de la termodinámica clásica, desde la energía interna y el trabajo hasta los ciclos de Carnot y la entropía.'
    },
    {
      id: 'd05', title: 'Manual del sistema hidráulico', author: 'Talleres Nervión', kind: 'manual',
      pages: 74, bytes: 3100000, modified: '2026-10-30', added: '2026-07-18',
      path: 'C:\\Users\\Marta\\Documentos\\Taller\\manual-hidraulico.pdf',
      tags: ['manuales'], status: 'indexed', favorite: false, progress: 0, tint: 'pizarra',
      excerpt: 'Antes de poner en marcha el sistema hidráulico, compruebe la presión de la instalación y revise que todas las válvulas de seguridad estén abiertas.'
    },
    {
      id: 'd06', title: 'Tesis: Lenguaje y memoria de trabajo', author: 'Elena R. Vidal', kind: 'academico',
      pages: 214, bytes: 18400000, modified: '2026-10-24', added: '2026-06-30',
      path: 'C:\\Users\\Marta\\Documentos\\Investigación\\tesis-memoria-trabajo.pdf',
      tags: ['estudios', 'universidad'], status: 'indexed', favorite: true, progress: 0, tint: 'ciruela',
      excerpt: 'La tesis examina cómo la memoria de trabajo condiciona la comprensión de estructuras sintácticas complejas en adultos jóvenes.'
    },
    {
      id: 'd07', title: 'Presupuesto de reforma — Cocina y baño', author: 'Estudio Mireia', kind: 'factura',
      pages: 8, bytes: 600000, modified: '2026-10-18', added: '2026-10-18',
      path: 'C:\\Users\\Marta\\Documentos\\Casa\\presupuesto-reforma.pdf',
      tags: ['facturas', 'obra'], status: 'indexed', favorite: false, progress: 0, tint: 'arena',
      excerpt: 'Presupuesto detallado para la reforma de cocina y baño, con materiales, mano de obra y plazos de ejecución.'
    },
    {
      id: 'd08', title: 'Recetario de invierno', author: 'Cocina de barrio', kind: 'recetario',
      pages: 52, bytes: 9700000, modified: '2026-10-02', added: '2026-01-14',
      path: 'C:\\Users\\Marta\\Documentos\\Cocina\\recetario-invierno.pdf',
      tags: ['recetas'], status: 'indexed', favorite: true, progress: 0, tint: 'arcilla',
      excerpt: 'Recetas sencillas para los meses fríos: guisos de cuchara, masas fermentadas y conservas que aprovechan la despensa.'
    },
    {
      id: 'd09', title: 'Factura 2025-114 — Estudio Mireia', author: 'Estudio Mireia', kind: 'factura',
      pages: 3, bytes: 200000, modified: '2026-09-28', added: '2026-09-28',
      path: 'C:\\Users\\Marta\\Documentos\\Facturas\\2025-114.pdf',
      tags: ['facturas', '2025'], status: 'indexed', favorite: false, progress: 0, tint: 'arena',
      excerpt: 'Factura correspondiente al diseño editorial y la maquetación del catálogo de otoño, con IVA incluido.'
    },
    {
      id: 'd10', title: 'Política de privacidad v4.2', author: 'Woffices', kind: 'contrato',
      pages: 22, bytes: 1100000, modified: '2026-09-19', added: '2026-09-19',
      path: 'C:\\Users\\Marta\\Documentos\\Woffices\\privacidad-v4.2.pdf',
      tags: ['legales'], status: 'indexed', favorite: false, progress: 0, tint: 'pizarra',
      excerpt: 'Esta política describe qué datos trata la aplicación, dónde se almacenan y cómo puede el usuario eliminarlos en cualquier momento.'
    },
    {
      id: 'd11', title: 'Catálogo de tipografías libres', author: 'Taller de edición', kind: 'catalogo',
      pages: 68, bytes: 12600000, modified: '2026-09-08', added: '2026-02-02',
      path: 'C:\\Users\\Marta\\Documentos\\Diseño\\tipografias-libres.pdf',
      tags: ['diseño'], status: 'indexed', favorite: false, progress: 0, tint: 'ciruela',
      excerpt: 'Selección de familias tipográficas libres para proyectos editoriales, con muestras, licencias y recomendaciones de uso.'
    },
    {
      id: 'd12', title: 'Actas del consejo — 12 de noviembre', author: 'Fundación Altamar', kind: 'informe',
      pages: 36, bytes: 2400000, modified: '2026-11-12', added: '2026-11-12',
      path: 'C:\\Users\\Marta\\Documentos\\Altamar\\actas-2025-11-12.pdf',
      tags: ['informes', '2025'], status: 'indexed', favorite: false, progress: 0, tint: 'salvia',
      excerpt: 'Acuerdos adoptados en la sesión ordinaria del consejo celebrada el 12 de noviembre de 2025.'
    },
    {
      id: 'd13', title: 'La casa de los espejos', author: 'Clara Miralles', kind: 'novela',
      pages: 288, bytes: 16800000, modified: '2026-11-30', added: '2026-03-11',
      path: 'C:\\Users\\Marta\\Documentos\\Libros\\la-casa-de-los-espejos.pdf',
      tags: ['novela'], status: 'indexed', favorite: true, progress: 0.34, tint: 'ciruela',
      excerpt: 'Al cruzar el umbral, Marta comprendió que la casa no guardaba recuerdos: los devolvía cambiados.'
    },
    {
      id: 'd14', title: 'Resonancia lumbar', author: 'Hospital San Rafael', kind: 'informe',
      pages: 6, bytes: 800000, modified: '2026-10-21', added: '2026-10-21',
      path: 'C:\\Users\\Marta\\Documentos\\Salud\\resonancia-lumbar.pdf',
      tags: ['salud'], status: 'notext', favorite: false, progress: 0, tint: 'arena',
      excerpt: 'Informe de resonancia magnética lumbar. Estudio sin contraste. Hallazgos y recomendaciones para seguimiento.'
    },
    {
      id: 'd15', title: 'Contrato de trabajo — plantilla 2026', author: 'Asesoría Bermejo', kind: 'contrato',
      pages: 9, bytes: 700000, modified: '2026-09-14', added: '2026-09-14',
      path: 'C:\\Users\\Marta\\Documentos\\Legal\\contrato-trabajo-2026.pdf',
      tags: ['legales', '2026'], status: 'indexed', favorite: false, progress: 0, tint: 'ocre',
      excerpt: 'Plantilla de contrato de trabajo indefinido conforme a la legislación vigente, con cláusulas de jornada, salario y confidencialidad.'
    },
    {
      id: 'd16', title: 'Mapa geológico de la sierra', author: 'Instituto Geográfico', kind: 'plano',
      pages: 2, bytes: 6200000, modified: '2026-08-27', added: '2026-08-27',
      path: 'C:\\Users\\Marta\\Documentos\\Campo\\mapa-geologico.pdf',
      tags: ['campo'], status: 'indexed', favorite: false, progress: 0, tint: 'salvia',
      excerpt: 'Mapa geológico de la sierra a escala 1:25.000, con unidades litológicas, fallas y puntos de interés.'
    },
    {
      id: 'd17', title: 'Cuaderno de viaje — Patagonia', author: 'Marta Ibáñez', kind: 'novela',
      pages: 64, bytes: 24500000, modified: '2026-12-04', added: '2026-12-04',
      path: 'C:\\Users\\Marta\\Documentos\\Viajes\\patagonia-cuaderno.pdf',
      tags: ['viajes'], status: 'indexing', favorite: false, progress: 0, tint: 'arcilla',
      excerpt: 'Cuaderno de viaje por la Patagonia austral: rutas, refugios, observaciones de campo y notas de lectura.'
    },
    {
      id: 'd18', title: 'Informe anual 2025 — copia local', author: 'Fundación Altamar', kind: 'informe',
      pages: 128, bytes: 8800000, modified: '2026-11-28', added: '2026-11-28',
      path: 'C:\\Users\\Marta\\Descargas\\informe-anual-2025 (1).pdf',
      tags: ['informes'], status: 'indexed', favorite: false, progress: 0, tint: 'ocre',
      excerpt: 'Copia local del informe anual 2025. El contenido coincide con el documento principal y no se indexa por separado.',
      duplicateOf: 'd01'
    },
    {
      id: 'd19', title: 'Escritura notarial — escaneo', author: 'Notaría de Chamberí', kind: 'contrato',
      pages: 4, bytes: 2100000, modified: '2026-12-02', added: '2026-12-02',
      path: 'C:\\Users\\Marta\\Documentos\\Legal\\escritura-2026.pdf',
      tags: ['legales'], status: 'failed', favorite: false, progress: 0, tint: 'pizarra',
      excerpt: 'Escritura notarial escaneada. El archivo presenta errores de lectura y no ha podido procesarse.'
    },
    {
      id: 'd20', title: 'Contrato de alquiler — copia 2019', author: 'Calle Serrano 41', kind: 'contrato',
      pages: 12, bytes: 900000, modified: '2026-07-15', added: '2026-07-15',
      path: 'D:\\Archivo\\2019\\contrato-alquiler.pdf',
      tags: ['legales'], status: 'missing', favorite: false, progress: 0, tint: 'arena',
      excerpt: 'Contrato de alquiler de 2019. El archivo se movió o eliminó fuera de la biblioteca.'
    }
  ];

  window.WD = { TINTS, TAG_COLORS, STATUS, KIND_META, READER_KIND, DOCS };
})();
