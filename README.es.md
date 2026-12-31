<div align="center">

<img src="assets/logo.png" width="104" alt="">

# AnyBattery

**Mira la batería de tu ratón, teclado, auriculares y mando inalámbricos junto al reloj de Windows.**<br>
Sin G HUB, Synapse, iCUE, GG, Armoury Crate ni ningún otro programa de la marca.

[**Descargar**](https://github.com/zbrou/AnyBattery/releases/latest) · [Dispositivos compatibles](#dispositivos-compatibles) · [Página web](https://zbrou.github.io/AnyBattery/es/) · [English](README.md)

<img src="docs/images/panel-es.png" width="470" alt="El panel de AnyBattery: la batería del ratón, los auriculares y el teclado, y las horas que les quedan">

</div>

- **Todas las marcas en un panel.** Le pregunta a cada aparato igual que lo hace su propio programa.
- **Diminuta.** Un archivo de menos de un mega que usa unos 2 MB de memoria mientras espera.
- **Solo pregunta.** Nunca toca luces, perfiles ni DPI.
- **A tu gusto.** Empieza con el aspecto y el color de tu Windows. Seis estilos, nueve temas, cuatro iconos y cuatro tamaños. Oculta un aparato con su ojo o ponle otro nombre.
- **Te avisa** cuando queda poca batería y, si quieres, cuando ya está cargada.
- **Aprende** cuánto dura cada batería con tu propio uso.
- **Sin internet, sin cuenta y sin telemetría.** En español, inglés, portugués, francés, alemán e italiano.

## Instalar

| | Archivo | |
| --- | --- | --- |
| **Instalador** | `AnyBattery-x64.msi` | La añade a Inicio y la arranca con Windows. No pide permisos de administrador. |
| **Portátil** | `AnyBattery-x64-portable.exe` | Funciona desde cualquier carpeta. Con un `settings.ini` vacío al lado, guarda ahí sus ajustes. |

Hay una versión de cada una para ordenadores con procesador ARM, con `Arm64` en el nombre. Necesita Windows 10 (1809) o posterior.

Puede que Windows diga que **ha protegido tu PC**: el programa es nuevo y no tiene un certificado de pago. Pulsa **Más información → Ejecutar de todas formas**.
Si quieres comprobar que un archivo lo ha hecho GitHub a partir de este código, ejecuta `gh attestation verify AnyBattery-x64.msi --repo zbrou/AnyBattery`.

La primera vez te pregunta si la quieres siempre a la vista, al lado del reloj. En Windows 10, arrastra el
icono hasta allí desde la flecha **˄** de la barra.

## Estilos y ajustes

<img src="docs/images/styles-es.png" alt="Los seis estilos: barras, anillos, pilas, relleno, números y compacto">

Así se ven los seis con el tema oscuro de Windows. También hay temas claros y de colores.

<img src="docs/images/settings-es.png" alt="Ajustes: iniciar con Windows y avisos, los aparatos con un ojo para ocultar cada uno, y el aspecto">

## Dispositivos compatibles

| Marca | Auriculares | Ratones y teclados |
| --- | --- | --- |
| **Logitech** | G733, G535, G533, G930, G933, G935, G522, G321, PRO X, ASTRO A20 X, A30, A50 | G y MX: cualquier ratón o teclado con receptor Unifying, Bolt o LIGHTSPEED |
| **Razer** | BlackShark V2 HyperSpeed, V3, V3 Pro, Kraken V4, Barracuda X, Hammerhead V3, Nari | Viper, DeathAdder, Basilisk, Naga, BlackWidow, DeathStalker, Pro Type |
| **SteelSeries** | Arctis 1, 7, 7+, 9, Pro, Nova 3, 4, 5, 7, Pro, Elite, GameBuds | Aerox 3, 5, 9, Prime, Rival, Apex Pro TKL, Mini |
| **Corsair** | VOID, HS55, HS70, HS80, Virtuoso | M65, M75, Dark Core, Scimitar, Ironclaw, Harpoon, Katar, Sabre, K57, K63, K65, K70, K100 |
| **HyperX** | Cloud II, III, Alpha, Flight, Stinger, MIX 2 | Pulsefire Dart, Haste 2, Fuse |
| **ASUS** | ROG Delta II, Delta S, Pelta, Cetra, Strix Go, TUF H3 | ROG Harpe, Keris, Gladius, Chakram, Spatha, Azoth, Falchion, Strix Scope II, TUF M4 |
| **Glorious** | GHS | Model O, O-, D, D-, I, O 2, D 2, I 2, PRO |
| **Redragon** |  | M719 Invader Pro, M801P Sniper Pro, M916 PRO 4K, M933, K1NG M999, Horus Pro, K707 |
| **Y más** | JBL Quantum, Turtle Beach Stealth, Sony INZONE y PULSE, Audeze, Alienware, MSI, Jabra, Skullcandy, EPOS | Attack Shark, Pulsar, LAMZU, G-Wolves, WLmouse, VGN, VXE, ATK, Ninjutso, Endgame Gear, Finalmouse, ZOWIE, VAXEE, Darmoshark, Rapoo, DAREU, Cooler Master, Lenovo Legion, Delux, Inphic, FNATIC, Genesis, HUAWEI, Philips Evnia; teclados AULA, AJAZZ, Akko, MonsGeek, Epomaker, MCHOSE, CHERRY, LEOBOG, Royal Kludge, Lofree |

**Mandos:** Xbox, DualSense, DualShock 4, Switch Pro, Joy-Con, Steam Controller, 8BitDo, GameSir, Flydigi y BEITONG.<br>
**Bluetooth:** cualquier aparato, de cualquier marca, cuya batería conozca Windows. También los portátiles.

La [lista completa](DEVICES.md) tiene más de 900 modelos de más de 100 marcas. Con aparatos reales la hemos probado con un Razer Viper V3 Pro y unos Logitech G733; el resto está escrito a partir de documentación, capturas y otros proyectos libres, y se prueba contra esas conversaciones grabadas. Si el tuyo falla, dilo y se arregla.

Los teclados Keychron con su firmware de fábrica solo dan su nivel por Bluetooth.

Un nivel con **≈** se calcula a partir del voltaje de la batería, o viene de un aparato que solo conoce unos pocos pasos.

**¿Falta el tuyo?** Abre **Ajustes → Dispositivos → Crear informe** y pégalo en una [incidencia nueva](https://github.com/zbrou/AnyBattery/issues/new?template=device.yml). Si sabes algo de código, [añadir un dispositivo](CONTRIBUTING.md#adding-a-device) suele ser una línea.

## Cómo trata a tus aparatos

Otros programas de este tipo han dejado pantallas encendidas, teclados despiertos y mandos sin responder en los juegos. AnyBattery sigue estas reglas:

- Pregunta cada cinco minutos. Puedes cambiarlo, o hacer que solo pregunte al abrir el panel.
- Nunca pregunta cuando no estás delante del ordenador, así que la pantalla se apaga y el teclado se duerme como siempre.
- A los aparatos ocultos no les pregunta nada, salvo que compartan receptor con otros.
- No envía nada que cambie cómo funciona un aparato. A los mandos de PlayStation por Bluetooth solo los escucha.
- Los modelos a los que les sienta mal la pregunta se quedan fuera, aunque se pudiera leer su nivel.

## Preguntas

**¿Necesito el programa de la marca?** No. Si lo tienes, pueden funcionar los dos a la vez.

**¿Por qué el nivel cambia un poco respecto al programa oficial?** Algunos aparatos solo dan su voltaje, y cada programa lo convierte en porcentaje a su manera.

**Pone «Apagado o en reposo».** El receptor está, pero el aparato no contesta. Mueve el ratón o enciende los auriculares.

**¿Dónde están los ajustes?** En `%APPDATA%\AnyBattery\settings.ini`. Al desinstalar se borran.

## Compilarla

Con [Rust](https://rustup.rs) instalado:

    cargo build --release
    powershell -ExecutionPolicy Bypass -File packaging/msi.ps1 -Program target/release/AnyBattery.exe -Out AnyBattery-x64.msi

La única dependencia es [`windows-sys`](https://crates.io/crates/windows-sys), las declaraciones de la API de Windows que publica Microsoft. [CONTRIBUTING.md](CONTRIBUTING.md) explica el código (en inglés).

## Gracias

A quienes averiguaron cómo hablan estos aparatos y lo compartieron: [OpenRazer](https://github.com/openrazer/openrazer), [Solaar](https://github.com/pwr-Solaar/Solaar), [HeadsetControl](https://github.com/Sapd/HeadsetControl), [rivalcfg](https://github.com/flozz/rivalcfg), [OpenLinkHub](https://github.com/jurkovic-nikola/OpenLinkHub), [ckb-next](https://github.com/ckb-next/ckb-next), [g-helper](https://github.com/seerge/g-helper), [SDL](https://github.com/libsdl-org/SDL), [Arctis Sound Manager](https://github.com/loteran/Arctis-Sound-Manager), [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor), [HaloBattery](https://github.com/HeyOkay/HaloBattery), [BatteryTray](https://github.com/qu1ncky/BatteryTray), [battery-hub](https://github.com/battery-hub/battery-hub) y muchos más. El código de AnyBattery es propio; el conocimiento es suyo. Cada controlador dice de dónde salen sus datos.

## Licencia

AnyBattery es gratis y su código está a la vista. Puedes usarla, modificarla y compartirla, siempre que digas que viene de [AnyBattery](https://github.com/zbrou/AnyBattery), de zbrou. **No se puede vender**, ni tal cual ni modificada. Las condiciones exactas están en [LICENSE](LICENSE), en inglés: Apache 2.0 con la [Commons Clause](https://commonsclause.com).

AnyBattery no tiene relación con ninguna de las marcas. Sus nombres son de sus dueños y solo se usan para decir qué funciona.
