FROM rust:1.97-alpine AS build
RUN apk add --no-cache build-base
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY web ./web
RUN cargo build --locked --release

FROM alpine:3.23
RUN addgroup -S -g 10001 feedback && adduser -S -D -H -u 10001 -G feedback feedback \
    && mkdir /data && chown feedback:feedback /data
COPY --from=build /src/target/release/openfeedback /usr/local/bin/openfeedback
COPY LICENSE THIRD_PARTY_NOTICES.txt /usr/share/doc/openfeedback/
ENV OF_DATA=/data OF_ADDR=0.0.0.0:8787
EXPOSE 8787
USER 10001:10001
HEALTHCHECK --interval=30s --timeout=4s --start-period=5s CMD wget -qO- http://127.0.0.1:8787/healthz || exit 1
ENTRYPOINT ["/usr/local/bin/openfeedback"]
