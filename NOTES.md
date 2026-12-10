# Notas

- `replaceInstanceMod` sigue legacy: descarga a `instance_dir/mods`, no
  publica en el almacén global ni toca el manifiesto. Las descargas nuevas
  (mods, paquetes de recursos y shaders, con sus dependencias) publican
  siempre en el almacén global y no se enlazan a ningún contenedor; el
  usuario los agrega a mano desde "Agregar contenido".
- Bloque G (scan/GC de blobs del dispositivo) NO está hecho: no hay
  limpieza de blobs huérfanos del store ni GC de archivos fuera del
  manifiesto. Quitar contenido de un contenedor solo borra el
  enlace/copia, nunca el blob.
- Compatibilidad: las entradas antiguas con `linkKind: "local"` y el
  setting obsoleto `content_download_destination` cargan sin romper (se
  avisa por log); esas entradas se tratan como archivos legacy sueltos,
  sin borrar nada del disco.
