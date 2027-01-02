# Guía

[🇫🇷 Français](guide.md) · [🇬🇧 English](guide.en.md) · 🇪🇸 Español

## 1. Primer arranque

1. Docker: `docker compose up -d` (ver [Instalación](../README.es.md#instalación)). Windows: ejecuta `Findarr-Setup.exe`.
2. Abre `http://localhost:3085`, elige el idioma, tu nombre de usuario y una contraseña (8 caracteres como mínimo); en Windows, también el puerto. Desde fuera de tu red (Internet, proxy) se pide además un **código de instalación**: lo muestra `docker compose logs app` (Windows: en `%LOCALAPPDATA%\Findarr\findarr.log`).
3. En ⚙️ Ajustes, rellena lo siguiente ([explicaciones paso a paso](setup.es.md)):
   - **TMDB**: la clave API gratuita (themoviedb.org → Ajustes → API);
   - **Indexador**: su nombre, su dirección Torznab y su clave (Prowlarr: `http://prowlarr:9696/1/`, la clave está en sus ajustes);
   - **Cliente de descargas** (qBittorrent, Transmission, Deluge o carpeta vigilada): dirección y credenciales. La carpeta de descargas puede quedar vacía: la aplicación pregunta al cliente su carpeta por defecto y la muestra;
   - **Plex** o **Jellyfin** (opcional): dirección y token (Jellyfin: clave API), para detectar lo que ya tienes;
   - **Organizar biblioteca** (opcional, se configura tras un primer Guardar): «Vigilar esta carpeta» añade la carpeta de descargas del cliente como carpeta de llegada (elígela con «Examinar…» si la aplicación la ve en otra ruta, caso de Docker), y luego una carpeta de destino por categoría, propuestas a partir de tus bibliotecas de Plex o Jellyfin. Mientras el modo sea «Simulación», no se copia nada.

Arriba, el punto de cada servicio está verde cuando la conexión funciona, rojo cuando falla y gris si no está configurado. El **idioma de la interfaz** (Français, English, Español), elegido en el primer inicio, se cambia en ⚙️ Ajustes.

## 2. Descargar un título

- **Película**: haz clic en el póster. Se propone la mejor versión (primero 1080p, después el idioma, después AV1 > H265 > H264, después más fuentes) y las demás justo debajo. **Descargar** la envía a tu cliente de descargas.
- **Serie**: se listan todas las temporadas y las que faltan en Plex quedan marcadas. Un solo botón las envía.
  - ¿Sin pack para una temporada? Sus episodios se toman uno a uno y los **episodios no encontrados se señalan** en rojo.
  - **Versiones ›** permite elegir otra versión de una temporada o un solo episodio.
- **Ya está en Plex o Jellyfin**: la ficha muestra tu versión junto a las del indexador. **🔁 Reemplazar mi versión** descarga la que elijas y la cambia al llegar; la antigua queda 7 días en la papelera. Para ello, Organizar biblioteca debe estar configurado, fuera de Simulación, y conservar los nombres originales.
- **Actor**: escribe su nombre, o haz clic en un actor del reparto, para ver su filmografía y lo que está en Plex.

## 3. Seguir los estrenos (descarga automática)

1. Pestaña **📅 Calendario**: elige tus países (solo España, España y Estados Unidos… cada persona tiene los suyos), próximos o recientes, una plataforma, películas o series.
2. **＋ Seguir** bajo un póster. Una serie se sigue desde la temporada mostrada.
3. Elige la **versión exigida** (idioma, códec): no se envía nada mientras no exista.
4. Para cada título seguido, elige **Auto: descargar y ordenar** o **Manual: avisarme** (aparece entonces un botón «Descargar» cuando está disponible). Si no tocas nada, es Auto.
5. En la página de inicio (pestaña Búsqueda), un aviso **🔔 Novedades** anuncia un episodio nuevo, una temporada nueva o una película estrenada entre tus títulos seguidos. Permanece 14 días; ✕ lo oculta. Un clic abre la ficha del título.

**¿Y las series que no sigues?** Si Plex o Jellyfin está configurado, la página de inicio muestra también **📺 Nuevas temporadas de tus series**: una vez al día, toda tu biblioteca se compara con TMDB. Para cada temporada que te falta, la aplicación dice si tu indexador la tiene, con tres botones: **📥 Descargar** (si la temporada aún está en emisión, el resto queda en seguimiento), **＋ Seguir**, o **No me interesa** para las series que has dejado (se pueden volver a mostrar, al final de la lista). Recibes un aviso cuando una nueva temporada está disponible en el idioma y el códec exigidos. Una temporada que tuviste y borraste no se propone. Para desactivarlo todo: ⚙️ Ajustes → Servidor multimedia.

Cada 15 minutos (ajustable de 15 minutos a 2 horas en los ajustes de la descarga automática), la aplicación lee las últimas novedades del indexador (una sola petición) y solo busca un título si aparece ahí, más una búsqueda real al día. Un título que ya está en Plex no se vuelve a descargar, ni uno ya enviado.

Salvaguardas: CAM/TS ignorados, 48 h de espera antes de aceptar 720p, 6 envíos como máximo por pasada. **Comprobar ahora** fuerza una búsqueda; el interruptor **Activado / En pausa** lo detiene todo.

La pestaña **🕘 Historial** lista todos los envíos, manuales y automáticos.

## 4. Compartir con tu entorno

1. ⚙️ Ajustes → **👥 Invitados**, «Añadir un invitado»: un nombre de usuario (p. ej. «Sophie») y una contraseña (mínimo 8 caracteres, distinta de la tuya). Una cuenta por persona.
2. En cuanto se crea la cuenta, la app muestra un **mensaje listo para enviar** (dirección, nombre, contraseña): toca **📋 Copiar el mensaje** y pégalo en WhatsApp, un SMS o un correo. La contraseña no se podrá mostrar de nuevo. El botón 🎲 propone una. Rellena antes «Dirección del sitio para los invitados» (y Guardar) si tus invitados no abren la app desde tu casa. En la página de acceso cada uno rellena «Nombre de usuario» (tú: el elegido en el primer inicio; déjalo vacío si tu instalación es anterior a la 2.4 y no tiene nombre); el nombre del invitado aparece luego arriba («👥 Sophie»). En su primer acceso, un pequeño tutorial le explica la app (botón ❓ para volver a verlo). Puede guardar un título para más tarde con **☆ Mi lista** (búsqueda, ficha, calendario): su lista aparece en su inicio con el estado de cada título y solo él la ve. Con Plex, también puede tocar **Vincular mi cuenta de Plex**: tiene entonces «Añadir a mi watchlist de Plex» como tú, en su propia watchlist, y «Mi lista» se copia allí.
3. Un invitado busca películas, series y actores, ve lo que ya está en Plex o Jellyfin y el calendario de estrenos. No tiene ajustes, ni historial, ni títulos seguidos, ni descargas.
4. Para que también pueda conseguir títulos, marca «Puede descargar» en su cuenta: entonces ve las versiones disponibles y el botón 📥 Descargar, y sus envíos aparecen con su nombre en el historial.
5. Sin derecho de descarga, el invitado ve **🙋 Hacer una solicitud** en un título que no está en Plex. La recibes en la pestaña **🙋 Solicitudes**: la aplicación dice si el título está disponible, y un botón basta para descargarlo, o para que se descargue solo en cuanto salga. La respuesta se guarda 30 minutos: «🔄 Comprobar ahora» la renueva al momento. «Ver las versiones» permite elegir otra; «✕ Rechazar», decir que no. El invitado sigue el estado en «Mis solicitudes» en su inicio. Una ventana también le propone recibir un aviso en su dispositivo cuando esté listo (dirección https; en iPhone, explica cómo añadir la aplicación a la pantalla de inicio).
6. «Cambiar la contraseña» o «Borrar» cierra la sesión de ese invitado, y solo la suya (tras un cambio se ofrece un nuevo mensaje de invitación).

## 5. Si algo falla

| Síntoma | Pista |
|---|---|
| «… no está configurado» | El ajuste correspondiente está vacío (⚙️ Ajustes). |
| «Clave API … no válida o caducada» | La clave del indexador es incorrecta o ha caducado. |
| «… limita las solicitudes» | El indexador limita el ritmo: espera un minuto. |
| «… no responde», «… rechaza el usuario o la contraseña» | Mira [Una conexión sigue en rojo](setup.es.md#rouge). |
| «Ya está en qBittorrent» | Normal: el torrent ya está ahí, no se añade dos veces. |
| Un título seguido no arranca | Su línea en «Mi lista de seguimiento» dice por qué (aún no ha salido, falta la versión exigida…). |
| Un comportamiento raro, difícil de explicar | Activa «🩺 Registro de mis sesiones» en ⚙️ Ajustes, repite el gesto y pulsa «Descargar el registro». Contiene títulos: léelo antes de enviarlo. |
| Contraseña olvidada | Detén la aplicación, borra `auth.json` en la [carpeta de ajustes](#6-copia-de-seguridad) y vuelve a arrancar: eliges un nuevo nombre y una nueva contraseña al abrirla (las cuentas de invitado se borran con este archivo: hay que crearlas de nuevo). |

## 6. Copia de seguridad

Tus ajustes (y tus claves), la lista de seguimiento y el historial están en una sola carpeta: `data/`, junto a `docker-compose.yml`, o `%LOCALAPPDATA%\Findarr` en Windows. Cópiala para hacer una copia de seguridad; no la compartas.
