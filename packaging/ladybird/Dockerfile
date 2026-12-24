# Builds our Ladybird fork on Debian 13, the oldest C library of the systems the packages are for. Ladybird
# needs a newer Qt than Debian 13 has: Qt's own build of it goes into /opt/qt, and from there into the packages.
FROM debian:trixie
RUN apt-get update \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
      ca-certificates curl git build-essential autoconf autoconf-archive automake libtool cmake ninja-build pkg-config \
      python3 python3-venv nasm tar unzip zip patchelf file bison flex gperf \
      libdrm-dev libgl1-mesa-dev libegl-dev libncurses-dev libpipewire-0.3-dev libpulse-dev libwayland-dev wayland-protocols \
      libxcb-icccm4-dev libx11-dev libx11-xcb-dev libxkbcommon-dev libxkbcommon-x11-dev libxext-dev libxrandr-dev libxi-dev \
      libvulkan-dev glslang-tools libfontconfig-dev libfreetype-dev libdbus-1-dev libglib2.0-dev libsystemd-dev linux-libc-dev \
 && rm -rf /var/lib/apt/lists/*
# Debian 13's GCC 14 cannot compile all of Ladybird; this is the Clang its own instructions name (apt.llvm.org).
RUN curl -fsSL https://apt.llvm.org/llvm-snapshot.gpg.key -o /etc/apt/keyrings/llvm.asc \
 && echo 'deb [signed-by=/etc/apt/keyrings/llvm.asc] https://apt.llvm.org/trixie/ llvm-toolchain-trixie-22 main' > /etc/apt/sources.list.d/llvm.list \
 && apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends clang-22 lld-22 llvm-22 \
 && rm -rf /var/lib/apt/lists/*
RUN python3 -m venv /opt/aqt && /opt/aqt/bin/pip -q install aqtinstall==3.3.0 \
 && /opt/aqt/bin/aqt install-qt linux desktop 6.10.3 linux_gcc_64 -m qtpositioning -O /opt/qt --base https://ftp.fau.de/qtproject \
 && chmod -R a+rX /opt/qt
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo
RUN curl -fsSL https://static.rust-lang.org/rustup/archive/1.28.2/x86_64-unknown-linux-gnu/rustup-init -o /tmp/rustup-init \
 && echo '20a06e644b0d9bd2fbdbfd52d42540bdde820ea7df86e92e533c073da0cdd43c  /tmp/rustup-init' | sha256sum -c \
 && chmod +x /tmp/rustup-init && /tmp/rustup-init -y --profile minimal --default-toolchain 1.98.0 --no-modify-path \
 && rm /tmp/rustup-init && chmod -R a+rwX /opt/rustup /opt/cargo
