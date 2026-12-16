# kesal-findarr

[🇫🇷 Français](README.md) · [🇬🇧 English](README.en.md) · 🇪🇸 Español

**Busca una película o una serie, mira qué tienes ya en Plex y envía la mejor versión a qBittorrent con un clic.** Sigue los estrenos de las plataformas: lo que sale se descarga solo, en la versión que hayas elegido.

Una pequeña aplicación web (un contenedor, un puerto) que habla con **TMDB**, con tu **indexador Torznab** (Prowlarr, Jackett o un tracker compatible), con **Plex** o **Jellyfin** (opcional) y con **qBittorrent**. Sin servidor de terceros, sin telemetría, sin comprobación de actualizaciones.

> No renombra ni ordena nada: los archivos llegan a la carpeta de descargas de qBittorrent. Para ordenarlos, mira [kesal-rangeur](https://github.com/keketrial/kesal-rangeur).

<p align="center">
  <img src="docs/saisons.jpg" alt="Temporadas" width="49%">
  <img src="docs/mobile-saisons.jpg" alt="Móvil" width="22%">
</p>
<p align="center">
  <img src="docs/calendrier.jpg" alt="Calendario" width="49%">
  <img src="docs/historique.jpg" alt="Historial" width="49%">
</p>

## Qué hace

**Buscar**
- Películas, series y actores, con sugerencias mientras escribes y tolerancia a los errores de escritura («frenshie shor» encuentra *Frenchie Shore*).
- Reparto clicable: la filmografía de un actor, indicando lo que ya tienes en Plex.
- Lo que ya está en Plex se detecta **episodio por episodio**: una temporada a medias solo ofrece lo que falta.

**Descargar**
- La mejor versión se elige por ti: 1080p tiene prioridad absoluta (4K solo si no hay 1080p), después AV1 > H265 > H264, después más fuentes. Se muestran tamaño, fuentes, códec y tiempo estimado.
- **Una temporada con un clic.** ¿Sin pack? Los episodios se toman uno a uno y la aplicación **avisa de los que faltan**.
- **Varias temporadas a la vez**: todas las temporadas que no están en Plex quedan marcadas y un solo botón las envía.

**Seguir los estrenos**
- Calendario de estrenos (películas nuevas, series nuevas, temporadas nuevas, próximos episodios) de Netflix, Prime Video, Disney+, Apple TV+, Canal+ y Paramount+, según TMDB.
- Un clic en «＋ Seguir»: el título se descarga en cuanto aparece en tu indexador, si no está ya en Plex.
- **Alertas en la página de inicio**: un episodio nuevo, una temporada nueva o el estreno de una película seguida aparece bajo el buscador durante 14 días (o hasta pulsar ✕), con su estado: ya en Plex, enviado a qBittorrent o aún sin descargar.
- Tú exiges la versión que quieres: idioma (MULTI VFF, MULTI, francés, cualquiera) y códec (H265, H265 o AV1, AV1, cualquiera). Mientras no exista, no se envía nada.
- Salvaguardas: versiones CAM/TS ignoradas, 48 h de espera antes de aceptar 720p, 6 descargas como máximo por pasada, nunca el mismo título dos veces.

**Además**: historial de envíos (manuales y automáticos), contraseña, indexador / idioma / país configurables, interfaz en **francés, inglés y español**.

Guía de uso: [docs/guide.es.md](docs/guide.es.md)

## Instalación

Necesitas Docker, una clave API de **TMDB** gratuita ([themoviedb.org → Ajustes → API](https://www.themoviedb.org/settings/api)), un cliente **qBittorrent** con su interfaz web y un indexador Torznab.

```bash
git clone https://github.com/keketrial/kesal-findarr.git
cd kesal-findarr
cp .env.example .env        # opcional: todo se puede ajustar también en la interfaz
docker compose up -d --build
```

Abre **http://localhost:3085**, elige tu contraseña y rellena ⚙️ Ajustes (TMDB, indexador, qBittorrent, Plex o Jellyfin): cada conexión se prueba al guardar. Desde fuera de tu red (Internet, proxy) se pide además un código de instalación que muestra `docker compose logs app`.

La imagen también se publica con cada versión: `ghcr.io/keketrial/kesal-findarr:latest` (sustituye `build: .` por `image:` en `docker-compose.yml`).

### Ajustes

Todo está en ⚙️ Ajustes; las variables de entorno solo dan valores iniciales. Los ajustes se guardan en `./data` (haz copia de seguridad, contiene tus claves).

| Variable | Función |
|---|---|
| `APP_PASSWORD` | Contraseña fija (si no: la eliges la primera vez que abres la aplicación) |
| `INDEXER_NAME`, `INDEXER_URL`, `INDEXER_KEY` | Tu indexador Torznab (p. ej. `http://prowlarr:9696/1/`) |
| `TMDB_KEY`, `TMDB_LANGUAGE`, `TMDB_REGION` | Clave de TMDB, idioma de los títulos (`es-ES`, `en-US`…), país de las plataformas (`ES`, `US`…); por defecto siguen el idioma de la interfaz |
| `APP_LANG` | Idioma de los mensajes del servidor antes de la primera visita (`fr`, `en`, `es`); después sigue el de la interfaz |
| `QBIT_URL`, `QBIT_USER`, `QBIT_PASS` | qBittorrent (interfaz web) |
| `QBIT_SAVEPATH`, `QBIT_CATEGORY` | Carpeta de destino vista por qBittorrent, categoría (`arr`) |
| `PLEX_URL`, `PLEX_TOKEN` | Plex, opcional |
| `JELLYFIN_URL`, `JELLYFIN_KEY` | Jellyfin, opcional (clave API: Panel de control → Claves API) |
| `MEDIA_SERVER` | `plex` o `jellyfin`; vacío = el que esté rellenado |
| `DOWNLOAD_SPEED_MBPS`, `PROCESSING_TIME_SECONDS` | Para el tiempo estimado |
| `TRUST_PROXY` | `1` detrás de un proxy inverso |
| `AUTH=off` | Desactiva la contraseña (solo si delante hay un proxy que autentica) |

Si Plex, Jellyfin o qBittorrent están en la máquina anfitriona: usa `http://host.docker.internal:PUERTO`. Un archivo `docker-compose.override.yml` (ignorado por git) permite añadir tus redes Docker o un DNS.

## Seguridad

- Una contraseña protege toda la interfaz y toda la API; cinco intentos fallidos bloquean la dirección 15 minutos.
- **No expongas el puerto directamente a Internet.** Usa una VPN (Tailscale, WireGuard) o un proxy inverso con HTTPS. Mira [SECURITY.md](SECURITY.md).

## Privacidad

La aplicación solo contacta con: TMDB (tus búsquedas y los identificadores de los títulos) y con el indexador, Plex o Jellyfin y qBittorrent que hayas configurado. Tu navegador carga los pósteres desde `image.tmdb.org`. Nada más: sin contador de instalaciones, sin comprobación de actualizaciones.

## Limitaciones

- La interfaz está disponible en francés, inglés y español (se elige en ⚙️ Ajustes; por defecto, el idioma del navegador). Los nombres de plataformas y de versiones se quedan como están.
- Las etiquetas de idioma que conocen los filtros (MULTI, VFF…) son las de las releases francófonas. «Cualquiera» desactiva el filtro.
- Plex o Jellyfin, uno a la vez (no Emby); solo qBittorrent. Con Jellyfin, el reconocimiento usa los identificadores TMDB de tus fichas, así que las películas y series deben estar identificadas (bibliotecas de tipo Películas / Series).
- El indexador debe admitir la búsqueda por identificador TMDB (`tmdbid`) para obtener buenos resultados; si no, la búsqueda recurre al título.
- Las fechas de las películas son las de TMDB (estreno en cines), no la fecha en que llegan a una plataforma.
- Sin música ni varias cuentas de usuario.

## Desarrollo

```bash
cd backend && npm ci && npm test          # pruebas del servidor (Node 20)
cd frontend && npm ci && npm start        # interfaz en desarrollo (proxy hacia localhost:3085)
```

## Avisos

Este producto usa la API de TMDB pero no está respaldado ni certificado por TMDB.

Esta herramienta automatiza búsquedas y envía archivos .torrent a *tu* cliente. No proporciona ningún indexador ni contenido. Eres responsable de lo que descargues, que debe cumplir las leyes de tu país.

## Licencia

[MIT](LICENSE)
