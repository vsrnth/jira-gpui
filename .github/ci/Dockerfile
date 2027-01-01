FROM ubuntu:24.04@sha256:541f4bc68ba6724c7bbf055e3f8e9fd1be134f690a5521a22e7904249ed82f09

RUN apt-get update \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
        build-essential \
        ca-certificates \
        cmake \
        libgtk-4-dev \
        pkg-config \
    && pkg-config --atleast-version=4.14 gtk4 \
    && rm -rf /var/lib/apt/lists/*

USER 1000:1000
