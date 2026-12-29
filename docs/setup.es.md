# Primera configuración, paso a paso

[🇫🇷 Français](setup.md) · [🇬🇧 English](setup.en.md) · 🇪🇸 Español

<a id="debut"></a>
## ¿Qué necesitas?

| | ¿Obligatorio? | Para qué sirve |
|---|---|---|
| [Clave de TMDB](#tmdb) | **Sí** (gratuita) | Buscar películas y series, los carteles, el calendario |
| [Indexador](#indexer) | Para descargar | Encontrar las versiones disponibles |
| [Cliente de descargas](#client) | Para descargar | Descargar los archivos (qBittorrent, Transmission, Deluge…) |
| [Plex o Jellyfin](#plex) | No | Ver lo que ya tienes |

**Sin indexador la aplicación funciona igualmente**: búsqueda, calendario, solicitudes de los invitados, orden de tus archivos. Puedes añadirlo más tarde.

Todo está en **⚙️ Ajustes**. Haz un bloque cada vez y luego **💾 Guardar**: una línea ✅ o ❌ junto al título indica si la conexión funciona. Si sale ❌, mira [Una conexión sigue en rojo](#rouge).

<a id="adresse"></a>
## ¿Qué dirección pongo?

Es lo que más suele fallar. Depende de dónde funcionan Findarr y el otro programa:

| Findarr | El otro programa | Dirección |
|---|---|---|
| Windows | En el mismo PC | `http://localhost:PUERTO` |
| Docker | En la misma máquina | `http://host.docker.internal:PUERTO` |
| Docker | En el mismo archivo `docker-compose.yml` | `http://nombre-del-servicio:PUERTO` |
| Donde sea | En otro dispositivo de casa | `http://DIRECCIÓN-IP:PUERTO`, por ejemplo `http://192.168.1.20:8080` |

Con Docker, **`localhost` no funciona**: es el contenedor de Findarr, no tu máquina.

Puertos habituales: qBittorrent `8080`, Transmission `9091`, Deluge `8112`, Prowlarr `9696`, Jackett `9117`, Plex `32400`, Jellyfin `8096`.

<a id="tmdb"></a>
## 1. La clave de TMDB

TMDB es la base de datos de películas y series. La clave es gratuita para uso personal. Hazlo mejor desde un ordenador: la página no está pensada para móviles.

1. Crea una cuenta en [themoviedb.org](https://www.themoviedb.org/signup) y confirma tu dirección con el correo que recibes.
2. Abre [Ajustes → API](https://www.themoviedb.org/settings/api) y solicita una clave, para uso personal.
3. Rellena el formulario. Para describir el uso basta una frase, por ejemplo «Aplicación personal para mi colección de películas». Si pide una dirección web, pon la de tu Findarr, por ejemplo `http://localhost:3085`.
4. Copia la **clave API** y pégala en ⚙️ Ajustes → TMDB. La página da también un largo «token de acceso de lectura»: también funciona.
5. **💾 Guardar**: aparece ✅ junto a TMDB. Ya puedes buscar una película.

<a id="client"></a>
## 2. El cliente de descargas

Elige el tuyo en la lista. Findarr habla con él a través de su **interfaz web**, que a menudo hay que activar. Deja vacía la carpeta de descargas: Findarr pregunta al programa dónde guarda los archivos.

<a id="qbittorrent"></a>
### qBittorrent

**Instalado en un PC**

1. En qBittorrent: **Herramientas → Opciones** y luego la página **Interfaz de usuario de la Web** («WebUI» en inglés).
2. Marca **interfaz Web (Control remoto)**.
3. Más abajo, en **Autenticación**, elige un nombre de usuario y una contraseña. Acepta.
4. En Findarr: la [dirección](#adresse) con el puerto `8080`, ese nombre y esa contraseña.

**Con Docker**

1. La interfaz web ya está activada. En el primer arranque, el usuario es `admin` y una contraseña provisional aparece en el registro: `docker logs qbittorrent` (pon el nombre de tu contenedor; `docker ps` lo muestra).
2. Abre `http://localhost:8080`, entra y elige tu propia contraseña en las opciones, página **Interfaz de usuario de la Web**. La contraseña provisional cambia en cada reinicio.
3. En Findarr: la [dirección](#adresse), el nombre y la contraseña.

<a id="transmission"></a>
### Transmission

1. **Editar → Preferencias**, pestaña **Remoto**.
2. Marca **Permitir control remoto**. El puerto es `9091`.
3. Si Findarr está en Docker o en otro dispositivo, desmarca **Solo permitir estas direcciones IP**, o añade la dirección de Findarr. En ese caso, mantén un nombre y una contraseña (**Usar autentificación**).
4. En Findarr: la [dirección](#adresse), más el nombre y la contraseña si los has puesto.

En un NAS o un servidor (`transmission-daemon`), estos ajustes están en `settings.json`: `rpc-enabled`, `rpc-whitelist`, `rpc-username`, `rpc-password`. Detén Transmission antes de modificar ese archivo.

<a id="deluge"></a>
### Deluge

1. **Preferencias → Complementos**: activa **WebUi** y luego, en la página **WebUi** que aparece, marca **Activar interfaz web**. En un servidor, es el servicio `deluge-web`.
2. Abre `http://localhost:8112`. La contraseña inicial es `deluge`: cámbiala.
3. Si se abre una ventana de conexión, elige tu Deluge y haz clic en **Conectar**.
4. En Findarr: la [dirección](#adresse) y la contraseña de la interfaz web (sin nombre de usuario).

Para encontrar fácilmente los envíos de Findarr, activa también el complemento **Label**.

<a id="folder"></a>
### Otro programa: la carpeta vigilada

rTorrent, Download Station de Synology y otros saben vigilar una carpeta. Elige **Carpeta vigilada** e indica esa carpeta: Findarr deja allí el archivo `.torrent` y tu programa hace el resto. Con Docker, la carpeta debe estar montada en el contenedor.

<a id="indexer"></a>
## 3. El indexador

El indexador es el buscador que encuentra las versiones para descargar. **Findarr no incluye ninguno**: tú conectas el que utilizas, y debes respetar las leyes de tu país. Lo más sencillo es usar Prowlarr o Jackett, que saben hablar con muchos sitios. Basta con uno de los dos.

### Prowlarr

1. Instala [Prowlarr](https://prowlarr.com) y ábrelo: `http://localhost:9696`.
2. **Indexadores → Añadir Indexador**, elige el tuyo y rellena lo que pide.
3. Haz clic en el nombre del indexador añadido y copia la **Url Torznab**. Se parece a `http://localhost:9696/1/api`: la cifra es el número del indexador.
4. Copia la **clave de API**: **Ajustes → General**, sección **Seguridad**.
5. En Findarr, bloque **Indexador**: pega la URL y la clave. Sustituye `localhost` si hace falta, mira [¿Qué dirección pongo?](#adresse).

### Jackett

1. Instala [Jackett](https://github.com/Jackett/Jackett) y ábrelo: `http://localhost:9117`.
2. **Add indexer** y elige el tuyo.
3. En su línea, haz clic en **Copy Torznab Feed**. La **clave API** está arriba a la derecha de la página.
4. En Findarr, bloque **Indexador**: pega la URL y la clave. Sustituye `localhost` si hace falta, mira [¿Qué dirección pongo?](#adresse).

Jackett instalado en Windows, y Findarr en Docker o en otro dispositivo: marca **External access** al final de la página de Jackett y luego **Apply server settings**. Si no, solo responde a su propio PC. Ponle también una contraseña (**Admin password**).

### Tu sitio da una dirección Torznab

Algunos sitios tienen la suya: pega su dirección y tu clave, sin Prowlarr ni Jackett.

**¿Varios indexadores?** Pon el mejor como principal y luego **＋ Añadir un indexador de respaldo** (tres como máximo). Con Jackett, la dirección `http://localhost:9117/api/v2.0/indexers/all/results/torznab/` consulta todos los que hayas añadido.

<a id="plex"></a>
## 4. Plex o Jellyfin (opcional)

**Plex**: la [dirección](#adresse) con el puerto `32400`, y tu token. Plex explica dónde encontrarlo: [Finding an authentication token](https://support.plex.tv/articles/204059436-finding-an-authentication-token-x-plex-token/) (en inglés). En resumen: abre una película en Plex desde el navegador, menú **⋯**, información de la película («Get Info») y luego **Ver XML** («View XML»); el token está al final de la dirección, después de `X-Plex-Token=`.

<a id="jellyfin"></a>
**Jellyfin**: la [dirección](#adresse) con el puerto `8096`, y una clave: **Panel de control → Claves API → Nueva clave API**.

Estas claves dan acceso a tu servidor: no las compartas, ni siquiera en una captura de pantalla.

## 5. La primera prueba

1. Busca una película de dominio público, por ejemplo *Nosferatu* (1922).
2. Abre su ficha: aparecen las versiones que encuentra tu indexador.
3. **📥 Descargar**: la descarga aparece en tu programa y en la página de inicio de Findarr.

¿No encuentra nada? Si la línea del indexador está en ✅, es que no tiene ese título. Prueba con otro.

Después, para colocar los archivos terminados en tu biblioteca, mira [Organizar biblioteca](../README.es.md#organizar-las-descargas-opcional).

<a id="rouge"></a>
## Una conexión sigue en rojo

| Mensaje | Qué hacer |
|---|---|
| Con Docker, «localhost» es el contenedor… | Sustituye `localhost` por `host.docker.internal`, o por la dirección IP de la máquina |
| … no responde / inaccesible | ¿Está encendido el programa? ¿Está activada su interfaz web? Abre la misma dirección en tu navegador (con Docker, `localhost` en lugar de `host.docker.internal`). Si se abre ahí pero no en Findarr, suele ser el cortafuegos de la máquina (para Jackett, mira también **External access** [más arriba](#indexer)) |
| qBittorrent rechaza el usuario o la contraseña | Compruébalos en tu navegador. Tras varios errores, qBittorrent bloquea el dispositivo un rato: reinícialo |
| Deluge: ningún demonio conectado | Abre la interfaz web de Deluge y haz clic en **Conectar** |
| Clave de TMDB no válida | Cópiala de nuevo entera, sin espacios, y comprueba que confirmaste tu correo en TMDB |
| Dirección incorrecta. Con Prowlarr… | Falta el número del indexador: `http://…:9696/1/`, no `http://…:9696` |
| Clave API no válida o caducada | Para Prowlarr y Jackett, hace falta **su** clave, no la del sitio |

¿Sigues atascado? [Abre un aviso](https://github.com/keketrial/kesal-findarr/issues) con el mensaje que aparece, tu instalación (Windows o Docker) y el programa afectado. **Nunca** pongas tus claves ni contraseñas.
