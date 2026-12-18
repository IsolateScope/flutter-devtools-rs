TraceFlare - a native profiler for Flutter apps
==============================================

Run
---
    bin/traceflare
    bin/traceflare --version
    bin/traceflare --connect <vm-service-url>

Requirements
------------
This build needs glibc 2.39 or newer: Ubuntu 24.04, Fedora 40 or later, or a
distribution of the same age or newer.

TraceFlare links these libraries at run time; install them with your package manager.
On Ubuntu or Debian:

    sudo apt-get install -y libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 \
      libvulkan1 libx11-xcb1 libxcb1 libfontconfig1 libfreetype6

The libraries are: libxkbcommon, libxkbcommon-x11, libwayland, libvulkan,
libx11-xcb, libxcb, libfontconfig and libfreetype. Other distributions name
them differently (Fedora: libxkbcommon, libxkbcommon-x11, libwayland-client,
vulkan-loader, libX11-xcb, libxcb, fontconfig, freetype).

TraceFlare draws with Vulkan, so you also need a Vulkan driver for your GPU, not only
the loader. On Ubuntu or Debian, mesa-vulkan-drivers covers most GPUs; use your
GPU vendor's driver if you have one.

Desktop entry and icons
-----------------------
To get TraceFlare in your application menu, copy the share/ folder into
your user data directory:

    mkdir -p ~/.local/share
    cp -r share/* ~/.local/share/

The desktop entry starts "traceflare" from your PATH, so also put
bin/traceflare on it, for example:

    mkdir -p ~/.local/bin
    cp bin/traceflare ~/.local/bin/

Licence: see LICENSE.
