# Notas

- `replaceInstanceMod` sigue legacy: no pregunta destino global/local ni
  toca el manifiesto del contenedor. Descarga a `instance_dir/mods` como
  siempre; el destino elegido solo aplica a descargas nuevas
  (`download_mods` / `download_resourcepacks` / `download_shaderpacks`).
- Bloque G (scan/GC de blobs del dispositivo) NO está hecho: no hay
  limpieza de blobs huérfanos del store ni GC de archivos fuera del
  manifiesto. Lo local se protege solo en deploy (no se borra al
  deshabilitar) y en `scan_available` (no se ofrece como legacy).
