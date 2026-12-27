FROM golang:1.26-alpine AS build
WORKDIR /src
COPY go.mod go.sum ./
RUN go mod download
COPY *.go ./
COPY web ./web
RUN CGO_ENABLED=0 go build -mod=readonly -buildvcs=false -trimpath -ldflags="-s -w" -o /openfeedback .

FROM alpine:3.23
RUN addgroup -S -g 10001 feedback && adduser -S -D -H -u 10001 -G feedback feedback \
    && mkdir /data && chown feedback:feedback /data
COPY --from=build /openfeedback /usr/local/bin/openfeedback
COPY --from=build /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY LICENSE THIRD_PARTY_NOTICES.txt /usr/share/doc/openfeedback/
ENV OF_DATA=/data OF_ADDR=0.0.0.0:8787
EXPOSE 8787
USER 10001:10001
HEALTHCHECK --interval=30s --timeout=4s --start-period=5s CMD wget -qO- http://127.0.0.1:8787/healthz || exit 1
ENTRYPOINT ["/usr/local/bin/openfeedback"]
