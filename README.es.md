# kesal-findarr

[🇫🇷 Français](README.md) · [🇬🇧 English](README.en.md) · 🇪🇸 Español

**Busca una película o una serie, mira qué tienes ya en Plex y envía la mejor versión a tu cliente de descargas con un clic.** Sigue los estrenos de las plataformas: lo que sale se descarga solo, en la versión que hayas elegido.

Una pequeña aplicación web (un contenedor, un puerto) que habla con **TMDB**, con tu **indexador Torznab** (Prowlarr, Jackett o un tracker compatible), con **Plex** o **Jellyfin** (opcional) y con tu **cliente de descargas** (qBittorrent, Transmission, Deluge o una carpeta vigilada). Sin servidor de terceros, sin telemetría, sin comprobación de actualizaciones.

Un **gestor de solicitudes y descargas** ligero y autoalojado para **Plex** y **Jellyfin**, escrito en **Rust** (imagen Docker de 10 MB para descargar, unas decenas de MB de memoria). Una pequeña alternativa a Sonarr/Radarr y Overseerr para un hogar: descarga automática de los episodios nuevos, calendario de estrenos de las plataformas y cuentas de invitado que pueden pedir títulos.

**Y ordena.** Cuando termina la descarga, el archivo se reconoce y se coloca en el lugar correcto de tu biblioteca: copiado (el original se queda, para seguir compartiendo) o movido, con su nombre original o renombrado, como prefieras. No se escribe nada mientras no salgas del modo simulación.

<p align="center">
  <img src="docs/es/recherche.jpg" alt="Búsqueda" width="49%">
  <img src="docs/es/rangement.jpg" alt="Organizar biblioteca" width="49%">
</p>
<p align="center">
  <img src="docs/es/calendrier.jpg" alt="Calendario" width="49%">
  <img src="docs/es/versions.jpg" alt="Versiones" width="49%">
</p>
<p align="center">
  <img src="docs/es/premier-lancement.jpg" alt="Primer inicio" width="40%">
  <img src="docs/es/mobile-saisons.jpg" alt="Temporadas en el móvil" width="22%">
</p>

## Qué hace

**Buscar**
- Películas, series y actores, con sugerencias mientras escribes y tolerancia a los errores de escritura («frenshie shor» encuentra *Frenchie Shore*).
- Reparto clicable: la filmografía de un actor, indicando lo que ya tienes en Plex.
- Lo que ya está en Plex se detecta **episodio por episodio**: una temporada a medias solo ofrece lo que falta.

**Descargar**
- La mejor versión se elige por ti: 1080p tiene prioridad absoluta (4K solo si no hay 1080p), después el idioma (si prefieres las versiones francesas), después AV1 > H265 > H264, después más fuentes. Se muestran tamaño, fuentes, códec y tiempo estimado.
- **Una temporada con un clic.** ¿Sin pack? Los episodios se toman uno a uno y la aplicación **avisa de los que faltan**.
- **Varias temporadas a la vez**: todas las temporadas que no están en Plex quedan marcadas y un solo botón las envía.
- **Reemplazar una versión**: la ficha de un título que ya está en Plex muestra la tuya (calidad, códec, tamaño) junto a las del indexador. «🔁 Reemplazar mi versión» descarga la nueva, la cambia al llegar y guarda la antigua 7 días.

**Seguir los estrenos**
- Calendario de estrenos (películas nuevas, series nuevas, temporadas nuevas, próximos episodios) de Netflix, Prime Video, Disney+, Apple TV+, Canal+ y Paramount+, según TMDB.
- Un clic en «＋ Seguir». En **Auto**, el título se descarga en cuanto aparece en tu indexador, si no está ya en Plex. En **Manual**, recibes un aviso y tú decides.
- **Alertas en la página de inicio**: un episodio nuevo, una temporada nueva o el estreno de una película seguida aparece bajo el buscador durante 14 días (o hasta pulsar ✕), con su estado: ya en Plex, enviado al cliente de descargas o aún sin descargar.
- **Nuevas temporadas de tus series**: una vez al día, todas las series de tu Plex o Jellyfin se comparan con TMDB, sin tener que seguirlas. Las temporadas estrenadas después de la última que tienes aparecen en la página de inicio, con lo que hay en tu indexador, y recibes un aviso cuando llega una nueva. No se descarga nada solo; se desactiva en ⚙️ Ajustes.
- Tú exiges la versión que quieres: idioma (MULTI VFF, MULTI, francés, cualquiera) y códec (H265, H265 o AV1, AV1, cualquiera). Mientras no exista, no se envía nada.
- Salvaguardas: versiones CAM/TS ignoradas, 48 h de espera antes de aceptar 720p, 6 descargas como máximo por pasada, nunca el mismo título dos veces.

**Además**: historial de envíos (manuales y automáticos), contraseña, indexador / idioma / país configurables, interfaz en **francés, inglés y español**.

Guía de uso: [docs/guide.es.md](docs/guide.es.md)

## Instalación

Para empezar basta con una clave de **TMDB** gratuita. Para descargar, necesitas además un cliente (**qBittorrent**, **Transmission** o **Deluge** con su interfaz web; cualquier otro mediante una *carpeta vigilada*) y un indexador Torznab (Prowlarr, Jackett o un tracker compatible).

**¿Es la primera vez? [Todo está explicado paso a paso](docs/setup.es.md)**: la clave de TMDB, qBittorrent, el indexador, qué dirección poner, qué hacer cuando sigue en rojo.

### Docker (NAS, Linux, Mac)

La imagen está lista para usar, para PC y ARM de 64 bits: no hay nada que compilar.

```bash
mkdir findarr && cd findarr
curl -O https://raw.githubusercontent.com/keketrial/kesal-findarr/main/docker-compose.yml
docker compose up -d
```

Abre **http://localhost:3085**. En el primer inicio, elige el idioma, tu nombre de usuario y tu contraseña, y rellena ⚙️ Ajustes (TMDB, indexador, cliente de descargas, Plex o Jellyfin): cada conexión se prueba al guardar. Desde fuera de tu red (Internet, proxy) se pide además un código de instalación que muestra `docker compose logs app`.

Se configura después; aplica los cambios con `docker compose up -d`. El puerto y la cuenta se escriben en un archivo `.env` junto a `docker-compose.yml` ([modelo](.env.example)), las carpetas en `docker-compose.yml`:

- **El puerto**: `APP_PORT=8080` para abrir la aplicación en el puerto 8080.
- **Tus carpetas**, para que la aplicación ordene los archivos: monta **una sola carpeta** que contenga las descargas y la biblioteca (`- /ruta/a/medios:/media`). La copia es entonces instantánea y no ocupa más espacio, salvo si el disco no lo permite (exFAT, algunas carpetas de red). Con dos volúmenes separados, cada archivo se copia entero.
- **Tu cuenta**: `PUID` y `PGID` (escribe `id` para conocerlos; 1000 por defecto), para que los archivos ordenados te pertenezcan. `0` = root.

Actualización: `docker compose pull && docker compose up -d`.

### Windows

Descarga **[Findarr-Setup.exe](https://github.com/keketrial/kesal-findarr/releases/latest/download/Findarr-Setup.exe)** y ejecútalo (Windows 10 u 11, 64 bits): sin Docker y sin ser administrador. Findarr se abre en tu navegador y se queda junto al reloj (clic derecho → Salir). En el primer inicio eliges el idioma, tu nombre de usuario, tu contraseña y el puerto.

- El programa no está firmado (los certificados son de pago): Windows puede mostrar «Windows protegió su PC». Haz clic en *Más información* y luego en *Ejecutar de todas formas*.
- Para abrirlo desde otro dispositivo de casa, acepta la pregunta del firewall de Windows.
- Ajustes y registro: `%LOCALAPPDATA%\Findarr`. Las variables de abajo se pueden escribir en un archivo `findarr.env` de esa carpeta.
- Actualización: ejecuta el nuevo instalador, tus ajustes se conservan.

### Desde el código

```bash
git clone https://github.com/keketrial/kesal-findarr.git && cd kesal-findarr
docker compose -f docker-compose.yml -f docker-compose.build.yml up -d --build
```

### Ajustes

Todo lo esencial está en ⚙️ Ajustes, y lo que guardas ahí tiene prioridad sobre las variables de entorno: no necesitas ninguna variable para empezar. Los ajustes se guardan en `./data` (Windows: `%LOCALAPPDATA%\Findarr`): haz copia de seguridad, esa carpeta contiene tus claves.

| Variable | Función |
|---|---|
| `APP_PORT` | Docker: puerto de la aplicación en la máquina (`3085`). Windows: se elige en el primer inicio y en ⚙️ Ajustes |
| `PUID`, `PGID`, `UMASK` | Docker: cuenta propietaria de los archivos ordenados (`1000`), permisos de los archivos creados (`022`) |
| `APP_USER`, `APP_PASSWORD` | Nombre y contraseña fijos (si no: los eliges la primera vez que abres la aplicación) |
| `INDEXER_NAME`, `INDEXER_URL`, `INDEXER_KEY` | Tu indexador Torznab (p. ej. `http://prowlarr:9696/1/`) |
| `TMDB_KEY`, `TMDB_LANGUAGE`, `TMDB_REGION` | Clave de TMDB, idioma de los títulos (`es-ES`, `en-US`…), país de las plataformas (`ES`, `US`…); por defecto siguen el idioma de la interfaz |
| `APP_LANG` | Idioma de los mensajes del servidor antes de la primera visita (`fr`, `en`, `es`); después sigue el de la interfaz |
| `DOWNLOADER` | Cliente de descargas: `qbittorrent` (por defecto), `transmission`, `deluge` o `folder` (deja los .torrent en `DOWNLOAD_FOLDER`) |
| `QBIT_URL`, `QBIT_USER`, `QBIT_PASS` | Dirección y credenciales del cliente elegido (el nombre `QBIT_*` se conserva para las instalaciones existentes; Deluge solo tiene contraseña) |
| `QBIT_SAVEPATH`, `QBIT_CATEGORY` | Carpeta de descargas vista por el cliente (vacía = su carpeta por defecto, detectada), categoría o etiqueta (`arr`) |
| `DOWNLOAD_PATHS` | Avanzado, rara vez necesario: correspondencia «ruta vista por el cliente = ruta aquí», una por línea, para las carpetas del cliente distintas de su carpeta de descargas (esta se configura en Organizar biblioteca, con «Examinar…») |
| `PLEX_URL`, `PLEX_TOKEN` | Plex, opcional |
| `JELLYFIN_URL`, `JELLYFIN_KEY` | Jellyfin, opcional (clave API: Panel de control → Claves API) |
| `MEDIA_SERVER` | `plex` o `jellyfin`; vacío = el que esté rellenado |
| `DOWNLOAD_SPEED_MBPS`, `PROCESSING_TIME_SECONDS` | Para el tiempo estimado |
| `TRUST_PROXY` | `1` detrás de un proxy inverso |
| `PUBLIC_URL` | Dirección pública que se escribe en el mensaje de invitación de los invitados |
| `RELEASE_LANG` | `fr` (por defecto: francés primero, VOSTFR al final), `vostfr` o `any` (solo códec y fuentes); también en ⚙️ Ajustes |
| `AUTH=off` | Desactiva la contraseña (solo si delante hay un proxy que autentica) |
| `RANGEMENT=off` | Quita la pestaña Organizar biblioteca |
| `MCP_TOKEN` | Abre la aplicación a un asistente de IA ([ver más abajo](#asistente-de-ia-mcp-opcional)) |

**Indexadores de respaldo.** En ⚙️ Ajustes → Indexador, añade hasta 3: se consultan cuando el principal está caído (y, opcionalmente, cuando no encuentra nada). El seguimiento automático solo acepta de ellos los resultados con el número TMDB del título.

Si Plex, Jellyfin o tu cliente de descargas están en la máquina anfitriona: usa `http://host.docker.internal:PUERTO`. Un archivo `docker-compose.override.yml` (ignorado por git) permite añadir tus redes Docker o un DNS.

### Organizar las descargas (opcional)

La pestaña **🗂️ Organizar biblioteca** (solo el propietario) coloca en tu biblioteca lo que tu cliente ha descargado: reconoce cada título con TMDB, elige la carpeta adecuada (películas, series, dibujos animados, telerrealidad, documentales, espectáculos), conserva los nombres originales o los cambia por nombres claros, copia o mueve los archivos (a elegir; la copia no duplica el espacio cuando el sistema de archivos lo permite) y avisa a Plex o Jellyfin. Detecta duplicados, sustituye una versión por una mejor, reúne las temporadas de una serie en una sola carpeta, y todo se puede deshacer desde el historial (una versión reemplazada queda 7 días en la papelera). Es la antigua aplicación kesal-rangeur, ahora integrada.

- **Al principio no se escribe nada**: arranca en *simulación* (propone, no toca nada). Pasa a *Manual* (tú validas cada elemento) o *Auto* cuando el resultado te convenza.
- **Todo se configura en un solo sitio: ⚙️ Ajustes.** Las conexiones (TMDB, Plex/Jellyfin, cliente de descargas) se introducen una vez, y el bloque «🗂️ Organizar biblioteca» de la misma página (mismos campos, mismo botón Guardar) sigue el recorrido de un archivo: la **carpeta de llegada** es la carpeta de descargas del cliente, detectada y propuesta en un clic; las **carpetas de destino** se proponen a partir de tus bibliotecas de Plex o Jellyfin; los nombres de archivo y las opciones avanzadas tienen valores por defecto. El modo (Simulación, Manual, Auto) se elige en la parte superior de la pestaña Organizar biblioteca. Solo hay que darle acceso a las carpetas: descomenta el volumen de `docker-compose.yml` (una sola carpeta que contenga descargas y biblioteca; en Windows no hay que hacer nada). Con Docker, las rutas son las **vistas desde el contenedor**.
- **Eliminar** (en «Por ordenar» y «Por decidir»): el elemento sale de la lista y de la carpeta de llegada, pero antes va a una papelera (`.kesal-corbeille`, dentro de esa carpeta) y solo se borra tras 7 días. Para ello la carpeta de descargas debe montarse **con escritura**; la biblioteca nunca se toca.
- Sus ajustes se guardan en la carpeta `rangement/`, junto a los demás. `RANGEMENT=off` desactiva la pestaña.

### Asistente de IA (MCP, opcional)

`kesal-findarr mcp` es un servidor [MCP](https://modelcontextprotocol.io): Claude Code, Claude Desktop o cualquier cliente MCP puede, **cuando tú lo pides**, buscar un título, ver si ya está en Plex o Jellyfin, elegir una versión y enviarla a tu cliente de descargas, gestionar el seguimiento automático, las alertas y las solicitudes de los invitados, y manejar Organizar biblioteca. Está desactivado por defecto: se activa con la variable `MCP_TOKEN` (32 caracteres como mínimo, por ejemplo `openssl rand -hex 24`). El token actúa como el propietario, pero solo en una lista fija de rutas: no abre los ajustes (claves, direcciones), las cuentas de invitado ni la contraseña. Organizar biblioteca sigue en simulación mientras no digas explícitamente lo contrario. Instalación y lista de herramientas: [docs/mcp.md](docs/mcp.md) (en inglés).

```sh
claude mcp add kesal-findarr -- docker exec -i findarr-app-1 kesal-findarr mcp
```

`findarr-app-1` es el nombre del contenedor con la instalación de arriba; `docker ps` muestra el tuyo.

### Invitados (familia, amigos)

En ⚙️ Ajustes → **Invitados**, crea **una cuenta por persona**: un nombre de usuario y una contraseña. Entran por la misma página que tú. Un invitado puede buscar películas, series y actores, ver lo que ya está en Plex o Jellyfin y consultar el calendario de estrenos. Los ajustes, el historial, los títulos seguidos, tu watchlist y las alertas les están cerrados **en el servidor** (no solo ocultos).

Por defecto, **un invitado no puede descargar**: el indexador no se consulta para él y no ve las descargas en curso. Marca «Puede descargar» en su cuenta para que pueda buscar una versión y enviarla al cliente de descargas; sus envíos aparecen con su nombre en el historial. El derecho se aplica al instante. Cambiar la contraseña de un invitado o borrar su cuenta cierra su sesión, sin tocar a los demás.

**Mensaje de invitación.** Tras crear una cuenta (o cambiar su contraseña), la app muestra un mensaje listo para enviar — dirección del sitio, nombre de usuario, contraseña — con un botón **📋 Copiar el mensaje** (y **📤 Compartir** en el móvil). La contraseña solo se guarda como hash: es el único momento en que se puede copiar. El botón 🎲 propone una contraseña legible. El campo «Dirección del sitio para los invitados» (o `PUBLIC_URL`) fija la dirección escrita en el mensaje; sin él se usa la dirección desde la que navegas, y un aviso indica que una dirección de la red local no funcionará para invitados en su casa.

**Mantener la sesión.** En la pantalla de acceso, la casilla **Mantener la sesión iniciada** viene marcada (sesión de 30 días en ese dispositivo); sin marcar, la sesión se cierra al cerrar el navegador.

**Ayuda de primer acceso.** En su primer acceso, el invitado ve un pequeño tutorial de 5 pasos (se reabre con el botón ❓).

**Watchlist de Plex de los invitados.** Con Plex, un invitado puede tocar **Vincular mi cuenta de Plex** (en su inicio o en una ficha): inicia sesión en la página de Plex y después **☆ Añadir a mi watchlist de Plex** escribe en *su* watchlist, nunca en la del propietario. Los títulos de «Mi lista» se copian allí. La app conserva su token de Plex (acceso a su cuenta) en el archivo `plexlinks.json` de sus ajustes hasta que la desvincule, Plex lo rechace o se borre al invitado.

**Mi lista.** Mientras no haya vinculado una cuenta de Plex, o con Jellyfin, un invitado tiene su propia lista «para ver» — botón **☆ Mi lista** en los resultados de búsqueda, en la ficha de un título y en las tarjetas del calendario. Aparece en su inicio con el estado de cada título («✅ Disponible en Plex» o «Aún no está en Plex»), también funciona con Jellyfin y nadie más la ve. Máximo 200 títulos; borrar al invitado borra su lista.

**Solicitudes.** Un invitado sin derecho de descarga ve un botón **🙋 Hacer una solicitud** (con una nota opcional) en la ficha de un título que no está en Plex o Jellyfin. Las recibes en la pestaña **🙋 Solicitudes** (contador, aviso en la página de inicio): una sola entrada por título aunque varios invitados lo pidan. Si la serie ya está en parte en el servidor, la solicitud abarca las temporadas que faltan (o una sola, a elección del invitado) y se cierra cuando están completas. La aplicación comprueba por sí sola cada solicitud en tu indexador y ofrece el botón adecuado: «📥 Descargar» si hay una buena versión en línea (en una serie en emisión, después se sigue el resto); «🤖 Esperar la versión adecuada» si no existe en el idioma y el códec elegidos para la descarga automática; «🤖 Descargar en cuanto sea posible» si el título aún no ha salido. Se avisa al invitado, que sigue el estado en «Mis solicitudes» en su inicio. Una película o una temporada descargada desde su ficha también cierra la solicitud. Como máximo veinte solicitudes pendientes por invitado.

**Notificaciones.** El propietario (⚙️ Ajustes → **🔔 Notificaciones**) y cada invitado (en su página de inicio) pueden activarlas en su teléfono u ordenador, sin instalar ninguna aplicación. El propietario recibe, a su elección, un aviso de cada solicitud nueva, de cada descarga iniciada (seguimiento automático o invitado), de cada título seguido disponible o llegado a la biblioteca y de cada nueva temporada disponible de una de sus series; el invitado, cuando su solicitud está aceptada, rechazada o disponible (justo después de archivarla, en cuanto Plex o Jellyfin muestra el título). El propietario también puede recibirlos por **Home Assistant**, **ntfy** o **Discord**. Las notificaciones en el dispositivo necesitan una dirección **https**; en iPhone y iPad hay que añadir primero la aplicación a la pantalla de inicio (botón Compartir) y abrirla desde ese icono.

## Seguridad

- Una contraseña protege toda la interfaz y toda la API; cinco intentos fallidos bloquean la dirección 15 minutos. Unas cuentas de «invitados» opcionales dan un acceso limitado (ver arriba).
- **No expongas el puerto directamente a Internet.** Usa una VPN (Tailscale, WireGuard) o un proxy inverso con HTTPS. Mira [SECURITY.md](SECURITY.md).

## Privacidad

La aplicación solo contacta con: TMDB (tus búsquedas y los identificadores de los títulos) y con el indexador, Plex o Jellyfin y cliente de descargas que hayas configurado. Con Plex, también contacta con plex.tv para tu watchlist y para los invitados que vinculan su cuenta. Tu navegador carga los pósteres desde `image.tmdb.org`. Nada más: sin contador de instalaciones, sin comprobación de actualizaciones.

Si activas las notificaciones: en un dispositivo pasan por el servicio del navegador (Google, Mozilla, Apple o Microsoft), **cifradas** de extremo a extremo; por Home Assistant, ntfy o Discord, el texto (título solicitado, nombre del invitado) se envía al servicio que hayas elegido. Los tokens y los dispositivos registrados se guardan en el archivo `notify.json` de sus ajustes.

## Limitaciones

- La interfaz está disponible en francés, inglés y español (se elige en ⚙️ Ajustes; por defecto, el idioma del navegador). Los nombres de plataformas y de versiones se quedan como están.
- Las etiquetas de idioma que conocen los filtros (MULTI, VFF…) son las de las releases francófonas. «Cualquiera» desactiva el filtro.
- Plex o Jellyfin, uno a la vez (no Emby); qBittorrent, Transmission, Deluge o una carpeta vigilada para descargar (Organizar biblioteca sabe que una descarga ha terminado con los tres primeros). Con Jellyfin, el reconocimiento usa los identificadores TMDB de tus fichas, así que las películas y series deben estar identificadas (bibliotecas de tipo Películas / Series).
- El indexador debe admitir la búsqueda por identificador TMDB (`tmdbid`) para obtener buenos resultados; si no, la búsqueda recurre al título.
- Las fechas de las películas son las de TMDB (estreno en cines), no la fecha en que llegan a una plataforma.
- En las series, TMDB sabe qué hay en el catálogo de una plataforma pero no qué episodio: el calendario solo lista series de la cadena de la plataforma o de sus socios directos (Hulu/ABC/FX para Disney+, CBS para Paramount+…). Una serie con licencia de otra cadena puede por tanto faltar.
- Sin música. Un solo propietario; las demás personas son cuentas de invitado (acceso limitado).

## Desarrollo

```bash
cd server && cargo test                   # pruebas del servidor (Rust)
cd server && cargo run                    # servidor en http://localhost:3085 (STATIC_DIR=../frontend/build para la interfaz)
cd frontend && npm ci && npm start        # interfaz en desarrollo (proxy hacia localhost:3085)
```

## Avisos

Este producto usa la API de TMDB pero no está respaldado ni certificado por TMDB.

Esta herramienta automatiza búsquedas y envía archivos .torrent a *tu* cliente. No proporciona ningún indexador ni contenido. Eres responsable de lo que descargues, que debe cumplir las leyes de tu país.

## Licencia

[GPL v3](LICENSE) desde la 2.1.0 (el organizador procede de kesal-rangeur, bajo GPL). Las versiones hasta la 2.0.1 siguen bajo licencia MIT.
