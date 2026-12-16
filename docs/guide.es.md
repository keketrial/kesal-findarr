# Guía

[🇫🇷 Français](guide.md) · [🇬🇧 English](guide.en.md) · 🇪🇸 Español

## 1. Primer arranque

1. `docker compose up -d --build`.
2. Abre `http://localhost:3085` y elige una contraseña (8 caracteres como mínimo). Desde fuera de tu red (Internet, proxy) se pide además un **código de instalación**: lo muestra `docker compose logs app`.
3. En ⚙️ Ajustes, rellena:
   - **TMDB**: la clave API gratuita (themoviedb.org → Ajustes → API);
   - **Indexador**: su nombre, su dirección Torznab y su clave (Prowlarr: `http://prowlarr:9696/1/`, la clave está en sus ajustes);
   - **qBittorrent**: dirección, credenciales y la carpeta de destino *tal como la ve qBittorrent*;
   - **Plex** o **Jellyfin** (opcional): dirección y token (Jellyfin: clave API), para detectar lo que ya tienes.

Los puntos de arriba se ponen en verde cuando cada servicio está configurado. El **idioma de la interfaz** (Français, English, Español) se elige en el mismo sitio; por defecto es el de tu navegador.

## 2. Descargar un título

- **Película**: haz clic en el póster. Se propone la mejor versión (primero 1080p, después AV1 > H265 > H264, después más fuentes) y las demás justo debajo. **Descargar** la envía a qBittorrent.
- **Serie**: se listan todas las temporadas y las que faltan en Plex quedan marcadas. Un solo botón las envía.
  - ¿Sin pack para una temporada? Sus episodios se toman uno a uno y los **episodios no encontrados se señalan** en rojo.
  - **Versiones ›** permite elegir otra versión de una temporada o un solo episodio.
- **Actor**: escribe su nombre, o haz clic en un actor del reparto, para ver su filmografía y lo que está en Plex.

## 3. Seguir los estrenos (descarga automática)

1. Pestaña **📅 Calendario**: elige próximos o recientes, una plataforma, películas o series.
2. **＋ Seguir** bajo un póster. Una serie se sigue desde la temporada mostrada.
3. Elige la **versión exigida** (idioma, códec): no se envía nada mientras no exista.
4. En la página de inicio (pestaña Búsqueda), un aviso **🔔 Novedades** anuncia un episodio nuevo, una temporada nueva o una película estrenada entre tus títulos seguidos. Permanece 14 días; ✕ lo oculta. Un clic abre la ficha del título.

Cada 30 minutos, la aplicación lee las últimas novedades del indexador (una sola petición) y solo busca un título si aparece ahí. Un título que ya está en Plex no se vuelve a descargar, ni uno ya enviado.

Salvaguardas: CAM/TS ignorados, 48 h de espera antes de aceptar 720p, 6 envíos como máximo por pasada. **Comprobar ahora** fuerza una búsqueda; el interruptor **Activado / En pausa** lo detiene todo.

La pestaña **🕘 Historial** lista todos los envíos, manuales y automáticos.

## 4. Si algo falla

| Síntoma | Pista |
|---|---|
| «… no está configurado» | El ajuste correspondiente está vacío (⚙️ Ajustes). |
| «Clave API … no válida o caducada» | La clave del indexador es incorrecta o ha caducado. |
| «… limita las solicitudes» | El indexador limita el ritmo: espera un minuto. |
| «Error de inicio de sesión en qBittorrent» | Dirección o credenciales incorrectas; dentro de Docker, `localhost` es el contenedor, no tu máquina (usa `host.docker.internal` o el nombre del contenedor). |
| «Ya está en qBittorrent» | Normal: el torrent ya está ahí, no se añade dos veces. |
| Un título seguido no arranca | Su línea en «Mi lista de seguimiento» dice por qué (aún no ha salido, falta la versión exigida…). |
| Contraseña olvidada | Detén la aplicación, borra `data/auth.json` y vuelve a arrancar: eliges una nueva contraseña al abrirla. |

## 5. Copia de seguridad

La carpeta `data/` contiene tus ajustes (y tus claves), la lista de seguimiento y el historial. Cópiala para hacer una copia de seguridad; no la compartas.
