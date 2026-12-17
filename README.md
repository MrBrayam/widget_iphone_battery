# iPhone Battery Tray (Rust)

Mini ícono nativo para la bandeja del sistema de Windows (al lado del reloj) que muestra en tiempo real el porcentaje de batería de tu iPhone conectado por **cable USB o Wi-Fi**.

## Características

- **100% Rust nativo** (`idevice` + `tray-icon` + Win32) — sin consola negra en modo `release`, consumo mínimo de RAM (~2 MB) y CPU (0%).
- **Conexión híbrida USB + Wi-Fi automática:** usa cable USB cuando está conectado y pasa a Wi-Fi (con descubridor mDNS integrado, sin necesidad de instalar Bonjour aparte) cuando desconectas el cable.
- **Ícono dinámico de alta legibilidad (`64×64`)** con números grandes, barra de carga inferior y escala de colores por nivel:
  - **Cian brillante:** carga completa (95%–100%).
  - **Verde brillante:** batería óptima (80%–94%).
  - **Verde lima:** batería buena (50%–79%).
  - **Amarillo:** batería media (31%–49%).
  - **Naranja:** batería baja (16%–30%).
  - **Rojo:** batería crítica (0%–15%) o servicio Apple no disponible (`!`).
  - **Violeta (`?`):** esperando confianza en el iPhone.
  - **Gris (`--`):** iPhone desconectado.
  - *Indicador superior verde sutil:* aparece cuando el iPhone está cargando activamente.
- **Menú contextual (clic derecho)**:
  - Muestra nombre del iPhone, porcentaje, estado y tipo de conexión (`USB` o `Wi-Fi`).
  - **Actualizar ahora** (consulta inmediata).
  - **Tamaño del ícono** (`100% Máximo`, `90%`, `80%`, `70%`, `60%`) — se guarda automáticamente en Windows.
  - **Tiempo de refresco** (`2 s`, `5 s`, `10 s`, `15 s`, `30 s`, `60 s` o **Personalizado** de `1` a `60` segundos) — se guarda automáticamente en Windows.
  - **Conectar por Wi-Fi (sin cable)** — activa o desactiva la lectura inalámbrica.
  - **Activar Wi-Fi en iPhone (usar cable)** — habilita `EnableWifiConnections` en tu iPhone con un clic.
  - **Iniciar con Windows** (activa/desactiva el inicio automático en el registro).
  - **Salir**.

## Requisitos en Windows

1. Tener instalada la app oficial **Dispositivos Apple (Apple Devices)** desde Microsoft Store (o iTunes).
2. Conectar tu iPhone por cable USB, desbloquearlo y tocar **"Confiar en esta computadora"** la primera vez.
3. *(Para usar sin cable por Wi-Fi)*: con el cable conectado una sola vez, haz clic derecho en el ícono → **Activar Wi-Fi en iPhone (usar cable)**. Luego ambos dispositivos solo deben estar en la misma red Wi-Fi.

## Compilar y ejecutar

```powershell
# Compilar ejecutable optimizado (sin ventana de consola)
cargo build --release

# Ejecutar la app en la bandeja del sistema
.\target\release\iphone-battery-tray.exe

# Probar una lectura rápida en consola (modo diagnóstico)
cargo run -- --once
```

> **Tip de Windows 11:** Si el ícono aparece dentro de la flechita `^` junto al reloj, arrástralo hacia afuera a la barra de tareas (o actívalo en *Configuración → Personalización → Barra de tareas → Otros iconos de la bandeja del sistema*) para verlo siempre al lado del reloj.
