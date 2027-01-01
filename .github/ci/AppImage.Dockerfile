FROM ubuntu:24.04@sha256:541f4bc68ba6724c7bbf055e3f8e9fd1be134f690a5521a22e7904249ed82f09

RUN apt-get update \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
        binutils \
        build-essential \
        ca-certificates \
        cmake \
        desktop-file-utils \
        file \
        imagemagick \
        libgtk-4-dev \
        librsvg2-bin \
        libxml2-utils \
        patchelf \
        pkg-config \
        squashfs-tools \
    && pkg-config --atleast-version=4.14 gtk4 \
    && rm -rf /var/lib/apt/lists/*

# Ubuntu 24.04 ships ImageMagick 6 with separate convert and identify commands.
RUN printf '%s\n' \
        '#!/bin/sh' \
        'set -eu' \
        'if [ "${1:-}" = identify ]; then shift; exec identify "$@"; fi' \
        'exec convert "$@"' > /usr/local/bin/magick \
    && chmod 755 /usr/local/bin/magick \
    && magick identify -version

USER 1000:1000
