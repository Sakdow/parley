# The system that builds and tests a release: the oldest one that the release supports, because a program needs a glibc
# at least as new as the one of its build. `./dev inside` uses it, on GitHub and on a computer.
FROM ubuntu:24.04
# `./dev clean` finds the old images by this label.
LABEL app-build=1

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        build-essential ca-certificates curl file git libfontconfig-dev libxcb1-dev openssh-client pkg-config procps python3 \
        libx11-xcb1 libxkbcommon0 libxkbcommon-x11-0 libvulkan1 libwayland-client0 libwayland-cursor0 libwayland-egl1 \
        mesa-vulkan-drivers gnome-keyring dbus \
    && rm -rf /var/lib/apt/lists/*

# The programs that read `RUSTUP_HOME`. The toolchain itself comes from the computer.
RUN curl -fsSL https://sh.rustup.rs \
    | CARGO_HOME=/usr/local/cargo RUSTUP_HOME=/tmp/rustup sh -s -- -y --profile minimal --default-toolchain none --no-modify-path \
    && rm -rf /tmp/rustup

RUN curl -fsSL "https://github.com/cargo-bins/cargo-binstall/releases/latest/download/cargo-binstall-$(uname -m)-unknown-linux-musl.tgz" \
    | tar -xz -C /usr/local/bin \
    && cargo-binstall --no-confirm --root /usr/local cargo-nextest cargo-deny cargo-machete typos-cli

ENV PATH=/usr/local/cargo/bin:$PATH
# No graphics card: the screens of the tests draw with the software driver of Mesa.
RUN ln -s "$(ls /usr/share/vulkan/icd.d/lvp_icd*.json | head -1)" /etc/software-driver.json
ENV VK_DRIVER_FILES=/etc/software-driver.json

# The files that a build makes belong to the user who starts it.
ARG USER_ID=1001
RUN useradd --uid "$USER_ID" --non-unique --no-create-home builder
