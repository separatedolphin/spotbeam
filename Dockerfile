# syntax=docker/dockerfile:1
FROM ubuntu:24.04

ARG TARGETARCH
ARG VERSION=0.2.0

LABEL org.opencontainers.image.title="Spotbeam"
LABEL org.opencontainers.image.description="Spotlight any spot on your screen and beam it straight into Antigravity — native Rust MCP server, live chat-box context indicator, and Point & Highlight overlay."
LABEL org.opencontainers.image.url="https://github.com/separatedolphin/spotbeam"
LABEL org.opencontainers.image.source="https://github.com/separatedolphin/spotbeam"
LABEL org.opencontainers.image.licenses="MIT"
LABEL org.opencontainers.image.version="${VERSION}"

COPY bin/${TARGETARCH}/spotbeam /usr/local/bin/spotbeam
COPY LICENSE README.md /usr/share/doc/spotbeam/

RUN chmod 0755 /usr/local/bin/spotbeam

ENTRYPOINT ["/usr/local/bin/spotbeam"]
CMD ["--help"]
