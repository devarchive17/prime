# Notas

- `replaceInstanceMod` reemplaza en `<gameDir>/mods`. Si el contenedor
  gestiona el mod, publica la versión nueva y actualiza el manifiesto en la
  misma transacción; nunca toca el blob anterior. Las descargas nuevas
  (mods, paquetes de recursos y shaders, con sus dependencias) publican
  siempre en el almacén global y no se enlazan a ningún contenedor; el
  usuario los agrega a mano desde "Agregar contenido".
- Bloque G (scan/GC de blobs del dispositivo) NO está hecho: no hay
  limpieza de blobs huérfanos del store ni GC de archivos fuera del
  manifiesto. Quitar contenido de un contenedor solo borra el
  enlace/copia, nunca el blob.
- Mundos como contenido (kind `world`): importar (ZIP/carpeta) desde
  Administrar mundos publica la base en el almacén global
  (`content/world/<sha1 de level.dat>/`, inmutable). Al agregarla a un
  contenedor se copia a `saves/` y queda independiente: jugarla no toca la
  base ni otros contenedores. El toggle mueve la copia entre `saves/` y
  `<gameDir>/.papi-off/worlds/`; quitar borra solo la copia local. Los
  mundos creados jugando quedan sueltos en el contenedor (sin toggle ni
  paso por el almacén) hasta que se importan a mano.
- Compatibilidad: las entradas antiguas con `linkKind: "local"` y el
  setting obsoleto `content_download_destination` cargan sin romper (se
  avisa por log); esas entradas se tratan como archivos legacy sueltos,
  sin borrar nada del disco.
