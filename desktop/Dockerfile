# Builds the app on a computer without the libraries for it, see docs/building.md.
FROM ubuntu:22.04
RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential ca-certificates curl file libayatana-appindicator3-dev \
    libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev libssl-dev \
    libwebkit2gtk-4.1-dev librsvg2-dev pkg-config rpm xdg-utils
