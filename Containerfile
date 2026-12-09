# incsact images. Targets:
#   runtime -> the MCP server: static musl binary on scratch, non-root
#   ocr     -> the same binary as `--ocr-worker` on Alpine with Tesseract (eng + tha)
# Build: podman compose build   (or: podman build --target runtime -t incsact .)

FROM docker.io/library/rust:1.98-alpine@sha256:7cc1c22d77d9432f7fe012a70e6d3e555af54c2a6832700ed7d553f1769ae89f AS build
RUN apk add --no-cache musl-dev cmake make perl clang ca-certificates
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src src
COPY examples examples
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked --bin incsact \
 && install -m 0755 target/release/incsact /incsact

FROM scratch AS runtime
COPY --from=build /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY --from=build /incsact /incsact
USER 10001:10001
ENV INCSACT_HOST=0.0.0.0
EXPOSE 8930
ENTRYPOINT ["/incsact"]

FROM docker.io/library/alpine:3.22@sha256:49340b346798875b5592e5d420241f2f9cfba5f47e62ebb1446a1b34734e898f AS ocr
# English from tessdata_fast (4 MB, LSTM only) instead of Alpine's 22 MB standard model;
# Alpine's Thai model is already the small one. Pinned by checksum.
ADD --checksum=sha256:7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2 \
    https://github.com/tesseract-ocr/tessdata_fast/raw/4.1.0/eng.traineddata /tmp/eng.traineddata
RUN apk add --no-cache tesseract-ocr tesseract-ocr-data-tha \
 && install -m 0644 /tmp/eng.traineddata /usr/share/tessdata/eng.traineddata \
 && rm /tmp/eng.traineddata \
 && adduser -D -H -u 10001 ocr
COPY --from=build /incsact /usr/local/bin/incsact
USER 10001:10001
ENV INCSACT_HOST=0.0.0.0
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/incsact", "--ocr-worker"]
