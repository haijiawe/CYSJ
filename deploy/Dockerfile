# 多阶段构建：产物只带可执行文件、前端静态页和根证书。
# 目标平台默认是构建机架构；跨架构构建用 docker buildx --platform。
FROM rust:1.100.1-bookworm AS build

RUN apt-get update \
    && apt-get install -y --no-install-recommends cmake nasm pkg-config libssl-dev \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /src
COPY . .

ENV CARGO_TARGET_DIR=/src/target \
    AWS_LC_SYS_NO_ASM=1 \
    CARGO_BUILD_JOBS=2

RUN cargo build --locked --release -p dimworld-cli

FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates libssl3 curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --home-dir /var/lib/dimworld --create-home dimworld

COPY --from=build /src/target/release/dimworld-cli /usr/local/bin/dimworld-cli
COPY --chown=dimworld:dimworld web /opt/dimworld/web

RUN mkdir -p /var/lib/dimworld && chown -R dimworld:dimworld /var/lib/dimworld /opt/dimworld

WORKDIR /opt/dimworld
USER dimworld
EXPOSE 8000

ENTRYPOINT ["/usr/local/bin/dimworld-cli"]
