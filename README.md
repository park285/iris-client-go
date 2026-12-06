# iris-client-go

Iris (카카오톡 메시지 브릿지)용 Go 클라이언트 라이브러리 SDK입니다.

## 설치 (Installation)

```bash
go get github.com/park285/iris-client-go/v6@v6.0.0
```

현재 지원 major는 `/v6`입니다. v5 소비자는 import와 module pin을 `/v6`·`v6.0.0`으로만 바꾸면 되며
공개 Go API와 Iris 인증 계약은 v5.2.1과 같습니다. `/v5/valkeydedup` 패키지가 루트 모듈에서 빠져서
major를 올렸습니다(`docs/MIGRATION-v6.0.0.md`). v4 이하에서 올라오는 소비자는 Iris 10.0.0의 인증 계약과
함께 전환하십시오. Iris 9 서버와의 혼용은 지원하지 않습니다. 공개 Go 메서드와 webhook v3·Valkey nonce 저장소 계약은 그대로이며
과거 마이그레이션 문서는 역사 문서입니다.

Valkey를 nonce 저장소로 쓸 때만 `github.com/park285/iris-client-go/adapters/valkeydedup`을
별도 모듈로 추가합니다. `/v5/valkeydedup`을 쓰던 코드는 import 경로만 바꾸며
`NewNonceStore`와 `webhook.WithNonceStore` 호출은 그대로입니다. 어댑터의 첫 게시 태그는
`adapters/valkeydedup/v1.0.0`이며 루트 SDK와 독립적으로 버전을 선택합니다.

SDK는 환경 변수를 읽지 않습니다. Base URL, bot-control 자격, transport, H3 CA·server name, webhook
비밀키는 모두 옵션으로 넘기며, 각 서비스의 설정 계층이 자기 env를 한 번 읽어 옵션을 조립합니다.

## 기동 epoch 인증

보호 요청은 같은 Base URL·TLS 신뢰 설정의 서명 없는 `GET /auth/epoch`를 먼저 호출합니다.
HTTP 200·1 KiB 이하의 단일 JSON 응답에서 정확한 소문자 32자리 hex `epoch`를 검증해
클라이언트별로 캐시합니다. 실패하면 보호 요청을 보내지 않고 `iris.ErrNotSent`를 반환하며,
구형 인증으로 넘어가지 않습니다. SDK 소유 HTTP1 transport는 계속 loopback probe 전용입니다.

보호 API nonce는 `<epoch32hex>.<random64hex>`이며 기존 5행 HMAC transcript에 포함됩니다.
HTTP 401의 검증된 `AUTH_EPOCH_MISMATCH` code만 논리 호출당 최대 한 번 캐시를 갱신하고
새 nonce·시각으로 재서명합니다. 원래 context/deadline, 본문과 `clientRequestId`, multipart
경계와 파일 `ReaderAt` 소유권을 유지합니다. 일반 401·5xx·전송 오류는 epoch 재시도 대상이
아니며 기존 외부 retry 정책과 앞선 `outcome_unknown`의 우선순위는 유지합니다.

## JSON 계약

SDK의 JSON 실행 경로는 Go 1.27 `encoding/json/v2`를 사용합니다. 디코더는 중복된 object
이름과 잘못된 UTF-8을 거절하고 struct field 이름을 대소문자까지 정확히 일치시킵니다. webhook
request와 HTTP response body는 하나의 완전한 JSON 값이어야 하며, media 응답의 닫힌
경계는 알 수 없는 field도 거절합니다.

typed JSON 응답의 공통 decode 경로는 압축 해제 후 본문 전체를 **16 MiB**로 제한합니다.
정확히 상한인 응답은 허용하고 초과 확인에 필요한 1 byte까지만 추가로 읽습니다.
strict media 경로의 1 MiB 상한과 trailer의 별도 byte/time 제한은 유지합니다.
`WithHTTPClient`로 넣는 client의 transport는 요청 context가 취소되면 응답 본문 Read를 풀어야 합니다. typed 응답 trailer drain의 시간 상한이 그 취소에 기댑니다.
상한 초과는 `errors.Is(err, iris.ErrResponseTooLarge)`로 식별합니다.
공통 decode 경로의 POST 초과 응답은 서버 처리 결과를 확인할 수 없어 `iris.ErrTransport`도 유지하지만
`iris.ErrRetryable`로 분류하지 않고, idempotency key가 있어도 SDK가 자동 재시도하지 않습니다.
이는 이전에 허용하던 16 MiB 초과 typed 응답의 지원을 제한하는 변경입니다.

JSON v2 기본값에 따라 nil slice와 map은 각각 `[]`와 `{}`로 인코딩됩니다. `omitempty` field는
JSON 관점에서 빈 값일 때 생략되며, 숫자와 bool의 기존 zero-value 생략 계약은 `omitzero`로
명시되어 있습니다. webhook의 raw JSON 값(`WebhookRequest.EventPayload`·`MessageJSON.EventPayload`·
`MessageContext.EventPayload()`)은 `encoding/json/jsontext.Value`입니다.

## 제네릭 메서드

타입 파라미터가 필요한 메서드는 Go 1.27 제네릭 메서드를 그대로 사용합니다.
`internal/client/transport`의 `doGet[T]`, `doSignedJSON[T]`, `postStrictJSON[T]`, `postJSON[T]`,
`retryPostJSON[T]`가 그렇습니다. 이들을 감싸는 패키지 수준 제네릭 함수 별칭이나 호환 래퍼는
두지 않습니다.

## Go 빌드와 린트

Git 체크아웃에서 `make lint build`를 실행하면 CI와 같은 린트와 빌드를 수행합니다.
기본 빌드·race 테스트 대상은 `vendor/` 밖의 Git 추적 `go.mod`가 있는 모듈입니다. `make fmt`와 `make lint`만 공통 스크립트의 `--list-modules` 목록을 씁니다.
`make test-race`는 공개 경로 `adapters/valkeydedup`의 소비자 계약도 검사합니다.
태그 릴리스에서는 `MODULES`로 해당 모듈을 지정합니다.

루트 `Makefile`이 포함된 소스 아카이브는 압축을 푼 루트에서 `make test`, `make test-race`, `make build`, `make tidy`를 실행할 수 있습니다.
이 대상들은 Bash 3.2에서도 아카이브의 `go.mod`에서 모듈을 찾으며, race 테스트는 선택한 모듈에 어댑터가 포함될 때 소비자 계약을 검사합니다.
루트 SDK만 빌드하려면 `make build MODULES=.`를 실행합니다.
배포된 어댑터 아카이브는 압축을 푼 아카이브의 `adapters/valkeydedup` 디렉터리에서
`GOWORK=off go build ./...`로 빌드합니다.

`make lint`는 공통 `go-lint-matrix.py`에 실행 파일 경로와 고정 버전을
`--golangci-lint`와 `--golangci-lint-version`으로 전달합니다.
스크립트는 루트 `.golangci.yml`로 호스트 구성에서 모듈 전체(`./...`)를 검사합니다.
다른 빌드 구성(`race` 등)은 그 구성을 요구한 파일이 있는 패키지만 검사하고,
테스트를 포함한 Git 추적 수기 Go 파일을 린터가 실제로 읽었는지 확인합니다.
이 저장소에는 추적되는 루트 `go.work`가 없어 각 모듈을 `GOWORK=off`, `-mod=readonly`로 검사합니다.

어댑터만 검사하려면 `make lint MODULES=adapters/valkeydedup`을 실행합니다. `MODULES`는 모듈별 린터 실행 범위만 줄이며, 추적 파일 전체의 금지 import·cgo 사전검사는 선택과 관계없이 먼저 통과해야 합니다.
`make lint`와 `make fmt`는 루트 `.golangci.yml`을 사용합니다.
`make fmt`는 선택한 경로 전체를 Git 추적 모듈 목록과 대조한 뒤, 각 모듈의 현재 빌드 구성에서 `golangci-lint run --fix`를 실행합니다.

`make lint`, `make fmt`, `make vulncheck`와 CI는 `scripts/ci/pre-push-gate.sh`에 고정한
`golangci-lint`·`govulncheck` 버전을 스택 공통 `scripts/ci/resolve-go-tool.py`에 전달합니다.
이 스크립트는 저장소의 Go 툴체인으로 호스트의 기본 CPU 명령어 수준에서 `CGO_ENABLED=0`으로 도구를 빌드합니다.
실행 파일을 선택할 때마다 사용자 캐시의 소유권·권한, SHA-256과 Go 빌드 정보를 확인합니다.
도구 실행 파일을 환경 변수나 Make 변수로 바꾸면 게이트가 실패합니다. Make 대상은 `GOWORK=off`로 실행합니다.

`go.mod`의 Go, `.python-version`의 CPython, `uv`가 설치되어 있고 도구와 프로젝트를 빌드하는 데 필요한
소스가 Go 모듈 캐시에 있으면 `GOPROXY=off make lint`로 오프라인에서도 린트를 실행할 수 있습니다.
`govulncheck`의 취약점 데이터베이스는 도구 소스와 별도로 준비해야 오프라인 검사가 가능합니다.

`.golangci.yml`의 `exclusions.rules`와 `exclusions.paths`에는 항목을 추가하지 않습니다.
`generated`와 `warn-unused`를 제외하면 비어 있어야 합니다.
위반은 먼저 코드로 고치고, 진짜 오탐인 경우에만 해당 줄의 `//nolint`·`#nosec` 주석에 사유를 적어
억제합니다.

## Rust 크레이트 (iris-client)

`iris-client/`는 같은 계약을 Rust로 옮긴 크레이트입니다. 저장소 루트가 Cargo 작업공간이며,
툴체인과 MSRV는 Iris와 같은 Rust 1.100.1(edition 2024)입니다. crates.io에는 게시하지 않으므로
소비자는 Git 커밋을 고정해 의존합니다. HTTP/3 계층(`iris-h3`)과 JSON 검증(`jsonv`)은
[park285/shared-rs](https://github.com/park285/shared-rs)의 크레이트를 씁니다. 소비자가 shared-rs 크레이트를 함께 쓰면
`iris-client`의 `Cargo.toml`이 가리키는 shared-rs rev와 글자까지 같은 rev로 고정해야 같은 크레이트가 두 벌 들어오지 않습니다.

```toml
[dependencies]
iris-client = { git = "https://github.com/park285/iris-client-go.git", rev = "<커밋 SHA>" }
iris-h3 = { git = "https://github.com/park285/shared-rs.git", rev = "<iris-client가 쓰는 shared-rs 커밋 SHA>" }
```

| Go | Rust |
|---|---|
| `iris.NewClient`와 옵션 | `iris_client::Client::builder()`의 `base_url`, `bot_token`, `transport`, `timeout`, `h3_ca_cert_file`, `h3_server_name`, `h3_dial_guard` |
| `iris.NewH3DialGuardForBaseURL` | `iris_client::BaseUrlDialGuard::new` |
| `webhook.NewDurableHandler`, `webhook.DecodeMessage`, `webhook.MessageContext` | `iris_client::webhook::Handler::builder`, `decode_message`, `MessageContext` |
| shared-go `kakaoformat.IsOpenChat` | `iris_client::webhook::is_open_chat(room_type, room_link_id)`. 방 링크 ID가 있거나 방 종류가 `O`·`o`로 시작하면 오픈채팅입니다. |
| `webhooksign.SignRequest` | `iris_client::webhooksign::sign_request` |

전송은 quinn·h3 기반 HTTP/3이고 TLS 공급자는 aws-lc-rs 하나이며 키 교환은 하이브리드 양자내성 `X25519MLKEM768`을 먼저 제안합니다. HTTP/1은 loopback `GET /health`·`/ready`
probe 전용입니다. 인증 epoch 발견과 갱신, client request ID 충돌과 재발급, 16 MiB 응답 한도,
webhook v3 서명은 Go SDK와 같은 계약이며, 서명 정규화와 webhook v3 서명은 Go 구현과 교차 검증했습니다.

답장 재발급은 `send_with_reissue(base, derive, is_pre_handoff_conflict, send)`가 맡습니다(shared-go `irisdurable.ReissueLadder.Run`).
세대 0은 `base`를 그대로 보내고, 발급 전 충돌이면 `derive(base, 세대)`로 만든 ID로 `REPLY_REISSUE_MAX_GENERATIONS`까지 다시 보냅니다.
`derive`에는 보통 `reissued_client_request_id`를, 충돌 판정에는 `Error::is_pre_handoff_client_request_id_conflict`를 넘깁니다.
실패는 `ReissueFailure`의 `Rejected`(충돌이 아닌 오류와 그 세대), `Exhausted`(마지막 세대도 충돌),
`Underivable`(다음 ID를 만들지 못함, 직전 충돌 오류를 함께 담음)로 나뉩니다. 취소는 future를 drop해 이뤄지므로 Go의 `ctx.Err()` 확인은 없습니다.
보낸 ID 순서와 실패 분류는 Go 구현과 같은 사례 5가지로 대조했습니다.

Go SDK와 다른 점은 다음과 같습니다.

- 호출별 `context`가 없습니다. 취소는 future를 drop해 이뤄지고, 시도마다 `timeout`이 적용됩니다.
- `ReplyFile`은 메모리의 `Bytes`를 보냅니다.
- 생략 가능한 조회 값은 0·빈 문자열 대신 `Option`으로 받습니다. `RoomEventsQuery`의 `event_type`·`limit`·`after`·`before`,
  `search_nickname_history_exact`의 `limit`, `QueryMemberStatsRequest`의 `limit`·`min_messages`, `QueryRecentMessagesRequest`의 `limit`(모두 `Option<NonZeroU32>`)이 그렇고,
  `get_members_with_profile_refresh`는 `profile_user_id`를 항상 보냅니다(새로 고치지 않으려면 `get_members`).
  `h3_ca_cert_file`은 경로(`impl Into<PathBuf>`)를 받고, 설정하지 않으면 H3 클라이언트를 만들지 않습니다. `send_multiple_images`는 이미지를 `&[Bytes]`로 빌립니다.
- 서명 시각을 구할 때 시스템 시계가 Unix epoch보다 앞서면 0으로 서명하지 않고 오류를 돌려줍니다.
- webhook 수락기(admitter)가 오류를 내거나 시간을 넘기면 503과 함께 `tracing` 경고를 남깁니다.
- 요청에 `Accept-Encoding`·`User-Agent`를 넣지 않고, 로그는 `tracing`으로 남깁니다.
- webhook `Handler::handle`은 HTTP 상태 코드를 돌려주며 응답 작성은 호출자 서버가 맡습니다. UTF-8이 아닌 헤더 값은 없는 값으로 봅니다.
- `HttpError`에는 공개 생성자가 없습니다.
- `/reply`는 한 번만 보냅니다. `WithReplyRetry`에 해당하는 재시도와 `TransportMetrics`는 없고, 429·전송 오류를 다시 보낼지는 `Error::is_retryable`과 `HttpError::retry_after`를 보는 호출부가 정합니다. 인증 epoch 불일치에 따른 재서명은 Go처럼 호출당 한 번 합니다.
  `Client::close` 뒤의 오류는 `Error::is_closed()`가 참이고 `is_retryable()`은 거짓입니다.
- `HttpError::retry_after`는 `Option<Duration>`이고, `HttpError::code`와 `Error::http_error_code`는 `Option<&str>`을 돌려줍니다. Go의 0·빈 문자열에 해당하는 값은 `None`입니다.
- `Error`·`HttpError`·`TransportError`는 `std::error::Error`입니다. 표시 문구에는 자기 층의 문맥만 담고 원인은 `source()`로 잇습니다.
  `source()`는 분류 표지를 건너뛰고 전송 계층의 `io::Error`·`hyper::Error`·`iris_h3::Error`와 JSON `serde_json::Error`까지 닿습니다.
  한 줄 로그는 `source()` 사슬을 `: `로 이어 씁니다(shared-rs `logging`의 오류 필드가 이렇게 출력함). `to_string()`만 쓰면 바깥 문맥만 남습니다.
  `Error`의 `Debug`는 사슬 전체를 보여 줍니다. `HttpError`의 표시·`Debug`는 요청 대상의 쿼리를 지웁니다(`url` 필드에는 그대로 남음).
  shared-rs `iris_h3`·`healthprobe`·`envutil` 오류도 같은 규칙입니다.
- webhook 서명 헤더(`X-Iris-Timestamp`·`X-Iris-Nonce`·`X-Iris-Signature`·`X-Iris-Body-Sha256`)나 `Host`가 두 번 이상 오면 첫 값을 쓰지 않고 거부합니다.
  HTTP/2 이상 요청은 `:authority`와 `Host`가 같은 authority를 가리켜야 하고(빈 `Host`는 없는 것으로 봄), HTTP/1.1 절대 형식 요청은 요청 URI의 authority로 서명을 확인합니다.
- `BaseUrlDialGuard`의 주소 갱신이 실패하면 TTL을 기다리지 않고 5초 뒤 다시 갱신합니다. 그동안은 이전 주소 집합을 그대로 씁니다.
- 오류 로그의 헤더 값 가림은 값이 빈 헤더 뒤에서 다음 줄로 넘어가지 않습니다. 다음 줄이 공백·탭으로 시작하는 접힌 줄일 때만 값으로 봅니다.
- HTTP/1 probe는 요청마다 새 연결을 열고 `Connection: close`를 보냅니다. Go는 keep-alive 연결을 다시 씁니다.
- GET·`fetch_media_chunk` 응답 본문이 이미 JSON 문법에 어긋난 뒤에 끊겨도 값의 끝을 찾기 전에 끊기면 결과 불명 `TransportError`로 봅니다.
  Go는 문법 오류에서 읽기를 멈추므로 같은 응답을 영구 오류로 돌려줍니다. 두 경우 모두 멱등 요청이라 재시도에 부수효과는 없습니다.
- H3 연결은 이름 조회 결과에서 IPv4부터 IPv4·IPv6를 번갈아 최대 4개 주소를 시도합니다(`iris_h3::candidates`). 앞 주소가 그 주소 때문에
  실패하면(dial guard 거부, 로컬 소켓 실패, QUIC handshake 시간 초과) 바로, 250 ms 안에 연결되지 않으면 그때 다음 주소를 시작하고,
  먼저 연결된 하나로 요청을 한 번 보냅니다. 상대가 응답한 실패(인증서·ALPN·QUIC 연결 오류)는 다른 주소를 시도하지 않습니다.
  시도 전체는 handshake 기한 10초 안이고, 모든 주소가 주소 때문에 실패하면 가장 앞 주소의 오류로 분류합니다. Go(quic-go)는 주소 하나만 골라 시도합니다.
- H3 handshake 기한 10초는 이름 조회와 dial guard 확인까지 덮습니다. Go에는 이 안쪽 기한이 없고 호출 `context`만 걸립니다. 어느 쪽이든
  dial 도중 기한이 지나면 그 HTTP 요청은 `ErrNotSent`가 아닌 결과 불명 전송 오류(`is_transport()`)입니다. Go도 guard 확인 중 `context` 기한이
  지나면 guard 오류 대신 `context deadline exceeded` 전송 오류를 돌려줍니다. guard 경로에서 `ErrNotSent`가 되는 것은 기한 전에 끝난 이름 조회
  실패와 guard 거부입니다.
- HTTP/1 probe는 같은 후보를 3초 dial 기한 하나 안에서 차례로 시도합니다. 앞 주소가 응답하지 않으면 그 주소가 기한을 모두 써서 다음 주소를
  시도하지 못하고, 오류는 마지막으로 시도한 주소의 것입니다. Go `net.Dialer`는 기한을 주소별로 나누고 주소 패밀리 사이에 300 ms 뒤 대체 연결을 시작합니다.
- `timeout`과 `DialGuardOptions`의 `ttl`·`resolve_timeout`은 30년을 넘는 값을 30년으로 줄여 씁니다(`Duration::MAX`도 받음).
- `parse_base_endpoint`와 `build()`는 `http::Uri`로 나타낼 수 없는 base URL(호스트의 `<`·`>`·`"` 등)을 거절합니다. Go는 같은 URL로 client를 만들고 첫 요청에서 실패합니다.

`make rust`는 `cargo fmt` 검사, clippy 게이트(`scripts/ci/cargo-clippy-gate.py`), `cargo test --workspace --locked`를
실행합니다. clippy에는 파일 길이 lint가 없으므로, clippy 게이트가 무시 대상이 아닌 `.rs` 파일이 800줄을 넘을 때도 실패로 돌립니다.
이 한도는 shared-go와 두 봇의 Go 린트 `file-length-limit`과 같습니다. `make rust-audit`는 `cargo audit`와 `deny.toml` 기준의 `cargo deny`를 경고까지 실패로 돌립니다.
두 대상은 pre-push 게이트(`scripts/ci/pre-push-gate.sh`)에 포함됩니다. CI는 `make rust`를, security 워크플로는 `make rust-audit`를
실행합니다. 태그 release 게이트(`scripts/ci/release-gate.sh`)는 Go 모듈만 검사합니다.

## 빠른 시작 (Quick Start)

### 1. 메시지 발송 (Sending Messages)

```go
import "github.com/park285/iris-client-go/v6/iris"

c, err := iris.NewClient(
    iris.WithBaseURL("https://iris-host:3001"),
    iris.WithBotToken(botToken),
    iris.WithH3CACertFile("/run/iris/h3-ca.crt"),
)
if err != nil {
    log.Fatalf("클라이언트 초기화 실패: %v", err)
}

// 텍스트 메시지 발송. 텍스트 발송 경로는 SendMessageAccepted 하나다.
accepted, err := c.SendMessageAccepted(ctx, "room-id", "Hello, World!",
    iris.WithThreadID("12345"),
)

// 이미지 메시지 발송. magic byte로 형식을 판별하지 못하면 요청 없이 오류를 반환한다.
accepted, err = c.SendImage(ctx, "room-id", pngBytes)

// 카카오톡 26.9.1 네이티브 서식으로 Markdown 변환
resp, err := c.SendRichText(ctx, "room-id", "**굵게** *기울임* ~~취소~~ ||스포일러||")
status, err := c.GetReplyStatus(ctx, resp.RequestID)

// 일반 파일 발송 (메모리 데이터 예시)
body := []byte("report body")
file := iris.NewReplyFile("report.txt", "text/plain", int64(len(body)), bytes.NewReader(body))
accepted, err = c.SendFile(ctx, "room-id", file,
    iris.WithClientRequestID("report:room-id:2026-07-22"),
)
```

`SendImage`와 `SendMultipleImages`는 호출자가 제공한 바이트를 읽습니다. 호출 중에는 이미지 버퍼를
그대로 유지하십시오. 성공 또는 오류로 반환한 뒤에는 버퍼를 변경하거나 재사용할 수 있습니다.

파일 전송은 기존 `iris.Sender`를 확장하지 않는 별도 `iris.FileSender` capability입니다. SDK는
1 byte 이상 30 MiB 이하의 단일 file part를 `multipart/form-data`로 스트리밍하며 전체 파일이나
multipart body를 메모리에 복제하지 않습니다. caller-owned `io.ReaderAt`, deterministic retry와
`clientRequestId` 계약은 [파일 reply 전송](docs/file-replies.md)을 참조하십시오.

`APIClient.SendRichText`는 `/reply`에 `type:"richtext"`를 보냅니다.
변환은 Iris가 수행하며, `WithMention`의 대상은 변환된 본문 기준입니다.
`SendRichText`는 최소 `Sender` 인터페이스에 포함하지 않습니다.
서버의 RichText 길이·서식·transport 계약은 [Iris README](https://github.com/park285/Iris#카카오-네이티브-서식-richtext)를 따릅니다.

Iris가 structured HTTP error를 반환하면 기존처럼 `errors.As(err, &httpErr)`로
`*iris.HTTPError`를 얻을 수 있습니다. 예외가 하나 있습니다. `WithReplyRetry`로 재시도하는 중에 앞선
시도가 결과 불명(transport 오류)으로 끝나면, 마지막 HTTP 오류가 `CLIENT_REQUEST_ID_*` code를 가진
409가 아닌 한 반환 오류는 `iris.ErrTransport`입니다. 이때 마지막 HTTP 오류는 메시지에만 남아
`*iris.HTTPError`와 code를 얻을 수 없습니다(아래 재시도 문단). `clientRequestId` 상태처럼
machine-readable code가 필요한 호출부는 `iris.HTTPErrorCode(err)`를 사용하십시오. code가 없거나
공개 token 계약을 벗어난 응답이면 빈 문자열을 반환합니다.
code는 SDK가 HTTP 오류 응답을 검증하면서 보존한 값만 사용합니다. `HTTPError.Body`는
잘리거나 redaction된 진단 문자열이며 machine-readable code의 원본이 아닙니다.
직접 만든 `&iris.HTTPError{Body: ...}`에서는 code가 반환되지 않습니다. 테스트에서 code가
필요하면 HTTP fixture에 실제 SDK 요청을 보내 얻은 오류를 사용하십시오.
machine-readable code는 전체 오류 본문이 **64 KiB 이하**이고 읽기 오류 없이 끝난 경우에만
파싱합니다. 정확히 상한은 허용하며 초과 감지용 1 byte와 bounded drain 외에는 더 읽지
않습니다. 초과·잘린 본문·읽기 오류에서는 HTTP status와 최대 512 byte 진단 excerpt만
유지하고 code를 비웁니다. 이를 `CLIENT_REQUEST_ID_FAILED`로 추정하거나 재발급하지 마십시오.

`409` 중 `CLIENT_REQUEST_ID_FAILED`는 durable queue handoff 이전 실패 — 즉 해당 id로
KakaoTalk 부수효과가 없었음 — 을 뜻하므로, 새 `clientRequestId`(예: `:r1`, `:r2`
generation suffix)로 **같은 payload**를 유한 세대 재전송하는 것이 안전하며 권장 처리입니다.
같은 409군의 `CLIENT_REQUEST_ID_OUTCOME_UNKNOWN`/`PAYLOAD_MISMATCH`/`ALREADY_EXISTS`와
code 없는 409는 이 보장이 없으므로 재발급 없이 종결하십시오.

`iris.WithReplyRetry(n)`은 `/reply`의 외부 시도를 최초 요청 포함 최대 `n`번으로 제한합니다. epoch mismatch 재서명은 논리 호출당 별도로 최대 한 번 추가합니다. HTTP 429는 항상,
보호 요청의 transport 오류는 `clientRequestId`가 있을 때만 같은 id로 재시도하며 5xx와 일반 4xx는 재시도하지
않습니다. 보호 요청의 전송 전 확정 실패(`iris.ErrNotSent`)도 `clientRequestId`가 있을 때만 재시도하며,
H3 egress 거부는 제외합니다. epoch 발견·갱신 또는 재생 본문 준비 실패, 오류 응답의 body 해제 실패,
재서명 예산을 소진한 epoch 거절, `Close()`로 닫은 H3 전송의 실패(결과 불명 `iris.ErrTransport`)는 **현재 논리 호출을 종결**합니다. 일시 실패의 `ErrRetryable`은 상위 worker가 다음
논리 호출을 판단하는 데 사용하며 SDK 내부에서 bootstrap을 다시 시도한다는 뜻이 아닙니다.
앞선 시도가 transport 오류로 끝나 결과를 알 수 없는데 이후 시도가 위 409 code 판정 없이
429·5xx·4xx나 준비 실패로 끝나면, SDK는 마지막 오류로 축약하지 않고 `iris.ErrTransport`(결과 불명)로
반환합니다. 마지막 오류는 메시지에만 남으며, 공개 `/auth/epoch`의 본문 code는 앞선 reply 결과를 판정하지 않습니다.
`GetReplyStatus`는 조회한 ID와 응답의 `requestId`가 정확히 같아야 상태를 반환합니다. 누락되거나 다른 ID의
응답은 `ErrTransport`와 `ErrPermanent`에 함께 일치하며 `ErrRetryable`·`ErrNotSent`에는 일치하지 않는 오류로
반환합니다. 이 오류는 조회 대상의 완료를 확인하지 못한 잘못된 관측이므로 결과 불명으로 격리해야 합니다.

`GetReplyStatus`의 `state`는 Iris wire 값 `queued`, `preparing`, `prepared`, `sending`, `handoff_completed`, `outcome_unknown`, `failed`를
그대로 전달합니다. `outcome_unknown`은 발신 실패가 증명되지 않은 상태이므로 `failed`처럼 재전송하지
마십시오. `failed` 응답의 `Reason`이 `iris.ReplyFailureReasonRoomNotJoined`(`room_not_joined`)이면 활성
KakaoTalk 계정이 그 방에 없어(참여한 적 없음, 나감, 내보내짐) bridge가 발송 전에 거절한 것입니다. 같은 방으로
재발급해도 결과가 같으므로 `iris.ReplyStatusRoomNotJoined(snapshot)`으로 판별해 재발급하지 마십시오. 그 밖의
실패에는 `Reason`이 없습니다.

전송 오류 분류는 다음과 같습니다.

| 오류 | 의미 | `iris.ErrRetryable` |
|---|---|---|
| `iris.ErrTransport`(`*iris.TransportError`) | 요청이 Iris에 도달해 처리됐는지 알 수 없는 결과 불명 | `TransportError.Idempotent`일 때만 참(GET·조회 POST, `clientRequestId`가 있는 reply) |
| `iris.ErrNotSent` | epoch 발견·갱신 실패, 검증된 epoch 거절, H3 egress 거부, guard의 dial 전 DNS 실패·취소, http1 probe 외 요청처럼 보호 동작의 부수효과가 없었음이 확정됨. epoch를 캐시한 보호 요청의 guard 없는 기본 h3 dial 실패는 여전히 `ErrTransport` | bootstrap의 5xx·429·network·timeout·취소와 검증된 epoch 거절은 참. egress 거부·미지원 transport/server·형식 오류·응답 상한 초과는 거짓 |
| `*iris.HTTPError` | Iris가 HTTP 응답을 돌려줌 | 5xx·429와 검증된 HTTP 401 `AUTH_EPOCH_MISMATCH`는 참. 이 epoch 거절은 `ErrPermanent`·`ErrAuthFailed`가 아님 |

`clientRequestId` 없는 reply의 transport 오류는 결과 불명이지만 같은 요청을 다시 보내면 부수효과가
중복될 수 있어 `ErrRetryable`이 아닙니다. 응답 상한 초과(`iris.ErrResponseTooLarge`)도 `ErrRetryable`이
아닙니다. 2xx 헤더를 받은 뒤 본문 수신이 끊기거나 시간을 넘기면 GET과 `FetchMediaChunk`도
`ErrTransport`(`Idempotent`)로 돌려주며, 받은 본문이 JSON 형식에 맞지 않는 응답은 재시도해도 같으므로 `ErrTransport`가 아닌 영구 오류입니다.
조회 POST(`QueryMemberStats`·`QueryRecentMessages`)는 reply POST처럼 응답 해석 실패를 모두 결과 불명 `ErrTransport`(`Idempotent`)로 돌려줍니다.
`HTTPError`, 요청 오류 메시지, 전송 실패의 `*url.Error`는 요청 대상의 쿼리를 지우고 경로만 남깁니다.

`iris.ClassifyReplyStatus(state)`는 wire 상태만 분류하는 순수 함수입니다. 입력을 trim하거나
대소문자·과거 별칭을 정규화하지 않습니다.

| 정확한 wire 입력 | `iris.ReplyStatusClass` 결과 |
|---|---|
| `queued`, `preparing`, `prepared`, `sending` | `iris.ReplyStatusPending` |
| `handoff_completed` | `iris.ReplyStatusHandoffCompleted` |
| `failed` | `iris.ReplyStatusFailed` |
| `outcome_unknown`, 빈 문자열, 그 밖의 모든 값 | `iris.ReplyStatusUnknown` |

Pending은 handoff 완료가 아니며 HandoffCompleted도 수신자 전달 확인은 아닙니다.
Failed 분류만으로 재전송이 안전하다고 판단해서는 안 됩니다. HTTP 오류와 nil snapshot,
polling 간격·예산, 취소·join, 재시도·재발급 정책은 봇 호출부가 계속 소유합니다.
함수는 snapshot을 변경하지 않으므로 세부 wire 상태가 필요한 호출부는 `snapshot.State`를
그대로 사용할 수 있습니다.

### 2. 웹훅 수신 (Receiving Webhooks)

웹훅 수신 경로는 durable admission 하나입니다. `webhook.NewDurableHandler`는 HMAC 검증을 통과한
메시지를 `webhook.MessageAdmitter`에 넘겨 HTTP `200 OK` 전에 durable 저장소에 commit합니다.
메시지 실행(dispatch)과 idempotency는 소비자의 inbox(저장소 unique key)가 소유합니다.

```go
handler, err := webhook.NewDurableHandler(inboxRuntime,
    webhook.WithWebhookToken(webhookSecret), // 필수. SDK는 환경 변수를 읽지 않는다.
    webhook.WithNonceStore(valkeydedup.NewNonceStore(valkeyClient)),
    webhook.WithAdmitTimeout(200 * time.Millisecond),
)
if err != nil {
    log.Fatalf("웹훅 핸들러 생성 실패: %v", err)
}
defer handler.Close()

http.Handle("/webhook/iris", handler)
```

#### inbox 저장 형식

`MessageAdmitter.AdmitMessage(ctx, msg *webhook.Message, body []byte)`의 `body`는 HMAC 검증을 통과한
Iris 원본 webhook 본문(`WebhookRequest` JSON)입니다. inbox에는 이 바이트를 그대로 저장하고, claim할 때
`webhook.DecodeMessage(body)`로 `*webhook.Message`를 복원합니다. 저장 형식의 정본은 Iris wire 계약이며
`webhook.Message`·`MessageJSON`은 JSON 태그가 없는 메모리 표현입니다. `DecodeMessage`는 handler와 같은
decode·검증·정규화 경로를 써서 admission 때 받은 `msg`와 같은 값을 만들며, Iris 계약을 벗어난 본문은
오류를 반환합니다. 과거 SDK가 `webhook.Message`를 JSON으로 직렬화한 행은 v4 이후 읽을 수 없으므로
전환 전에 inbox의 비종결 행을 비우십시오.

admitter가 이미 admit된 메시지라는 뜻으로 `webhook.ErrAlreadyAdmitted`(래핑 포함)를 반환하면 handler는 duplicate로 계측하고 `200 OK`를 반환합니다. 그 밖의 admission 오류와 종료 중 수신은 `503 Service Unavailable`입니다. 종료 budget이 있는 서비스는 `handler.CloseContext(ctx)`를 사용하면 grace 만료 후 진행 중인 admission context를 취소할 수 있습니다. `Close()`는 무제한 context로 `CloseContext`를 부르며, `io.Closer` 관례를 따르는 표면이라 폐기 대상이 아닙니다.

#### HMAC nonce 저장소

HMAC replay 방지용 nonce는 `webhook.WithNonceStore`로 명시한 `webhook.SetOnceNonceStore`에
set-once로 기록합니다. `WithNonceStore`는 `SetOnceNonceStore`만 받으므로 set-once 마커가 없는 저장소는
컴파일 시점에 거절됩니다. 저장소가 없으면 생성자가 오류를 반환하며 process-local default나 no-op
nonce store는 없습니다. Valkey 구현은 `valkeydedup.NewNonceStore`입니다. nonce 저장소 오류나
`WithNonceTimeout`(기본 `200ms`) 초과는 admission 전에 `503`으로 끝납니다.

#### HMAC v3-only 계약

receiver는 authority-bound signature v3만 검증하며 v2는 unknown version으로 거절합니다.
`webhooksign.SignRequest`는 v3만 생성합니다. 진단값은 `V3Validated`, `UnknownRejected`,
`MalformedRejected`의 고정 cardinality 필드만 노출합니다.

웹훅 송신 테스트나 smoke 도구에서는 `X-Iris-Message-Id`를 먼저 설정한 뒤 `SignRequest`로
signature v3 header를 생성합니다. `req.Host`가 설정된 경우 URL authority와 canonical parity가
없으면 서명하지 않습니다.

```go
req, err := http.NewRequest(http.MethodPost, targetURL, bytes.NewReader(body))
if err != nil {
    return err
}
req.Header.Set(webhook.HeaderIrisMessageID, messageID)
if err := webhooksign.SignRequest(req, secret, body); err != nil {
    return err
}
```

서명 version·필수 header·timestamp 창·`X-Iris-Message-Id`·target 검사는 본문을 읽기 전에 끝내며, 여기서
실패한 요청은 본문을 읽지 않고 `401`로 끝납니다. 본문 해시·서명·nonce 검사는 본문을 읽은 뒤 합니다.
본문 읽기 deadline이나 transport timeout은 인증·admission 전에 HTTP `408 Request Timeout`으로 거절합니다. Iris는 이를 설정된 발송 횟수·시간 지평 안에서 재시도하며, 재발송할 때는 같은 `messageId`와 새로운 HMAC nonce로 서명해야 합니다. 잘못된 JSON은 `400`, 본문 크기 초과는 `413`, 인증 실패는 `401`을 유지합니다.

`WithAdmitTimeout`은 durable commit의 deadline입니다. **기본값은 `30s`이며 `0` 이하를 넘겨도 "무제한"이 아니라 이 기본값으로 정규화됩니다.** deadline이 끝나면 다른 admission 오류와 동일하게 HTTP `503 Service Unavailable`을 반환하므로 발신자가 재시도할 수 있습니다. 발신자의 attempt timeout은 Iris runtime profile에 설정된 값입니다(`125s`는 공식 fixture의 예시). admission deadline은 그보다 짧게 설정하여, 저장소가 정체됐을 때 admission goroutine이 요청 context가 끊길 때까지 살아남아 종료(`Close`)까지 지연시키는 대신 빠르게 `503`으로 되돌릴 수 있게 하십시오.

### 3. 조회 API (Query APIs)

```go
rooms, err := c.GetRooms(ctx)
members, err := c.GetMembers(ctx, chatID)

// 멤버 통계 조회
stats, err := c.QueryMemberStats(ctx, iris.QueryMemberStatsRequest{
    ChatID: chatID,
    Limit:  20,
})

// 최근 메시지 내역 조회
msgs, err := c.QueryRecentMessages(ctx, iris.QueryRecentMessagesRequest{
    ChatID:     chatID,
    Limit:      50,
    ChatLogIDs: []string{"500", "300"}, // 선택적 exact filter, 최대 1,000개
})

// 사용자의 최신 이벤트와 다음 older page 조회
events, err := c.GetRoomUserEventsBefore(ctx, chatID, userID, 500, 0)
if len(events) > 0 {
    older, err := c.GetRoomUserEventsBefore(ctx, chatID, userID, 500, events[len(events)-1].ID)
}

for _, msg := range msgs.Messages {
    fmt.Printf("[%d] %s: %s\n", msg.SequenceID, msg.SenderName, msg.Message)
}
```

### 4. BotClient와 readiness

봇 서비스용 최소 인터페이스는 `iris.BotClient`(`Sender` + `Ping`)입니다. `Ping(ctx) error`는 서명 없는
`GET /ready`를 한 번 보내고 결과를 error로 돌려줍니다. 200 외의 응답은 `*iris.HTTPError`(4xx는
`iris.ErrPermanent`, 5xx는 `iris.ErrRetryable`)이고 전송 실패는 `*iris.TransportError`입니다. SDK는 Ping을
다시 시도하거나 로그를 남기지 않으므로 재시도 간격과 로그는 호출자(readiness handler, lifecycle waiter)가
소유합니다.

Base URL을 실행 중에 바꿔야 하는 소비자는 자기 패키지에서 `iris.NewClient`로 새 client를 만들어
교체합니다. SDK는 Base URL 회전 client를 제공하지 않습니다.

---

## 클라이언트 설정 옵션 (Configuration)

```go
c, err := iris.NewClient(
    iris.WithBaseURL("https://iris-host:3001"), // 필수
    iris.WithBotToken(botToken),                 // 필수. bot-control 서명 자격
    iris.WithH3CACertFile("/run/iris/h3-ca.crt"), // h3에서 필수. 시스템 루트로 넘어가지 않는다
    iris.WithTimeout(5 * time.Second),
    iris.WithReplyRetry(3),                      // 최초 요청을 포함한 최대 시도 횟수
    iris.WithTransport(iris.TransportH3),        // 생략하면 h3
)
```

`NewClient`는 옵션을 한 번만 적용하고, Base URL·bot token 누락, 잘못된 Base endpoint·transport, 없거나
읽을 수 없거나 형식이 맞지 않는 H3 CA를 생성 시점에 오류로 반환합니다. 호출마다 늦게 드러나는 초기화 오류 경로는 없습니다.

### 1. HTTP/3 전송 설정

Iris API의 기본 전송 프로토콜은 HTTP/3(QUIC)입니다. `WithTransport`를 생략하거나 비우면 `h3`이며, 이 경우
`https://` Base URL과 `WithH3CACertFile`이 필요합니다. H3 연결의 dial·handshake·idle 상한과 CA 파일 판정은
shared-go의 `github.com/park285/shared-go/transport/h3` 패키지와 같은 규칙을 따릅니다. 이 상한은 SDK에서 고정합니다.
헤더 없는 `CERTIFICATE` PEM 블록만 하나 이상 담아야 하며, 블록 사이와 앞뒤의 공백 외 데이터,
다른 종류의 블록이나 헤더가 있는 블록, 해석할 수 없는 인증서가 하나라도 있으면 거절합니다.

Base endpoint는 `iris.ParseBaseEndpoint`와 모든 client 생성 경로에서 같은 문법으로 검증합니다. 절대 `http`/`https` URL과 host가 필요하며 opaque URL, userinfo, query, fragment(경로 뒤 `#…` 포함)는 허용하지 않습니다. 포트를 쓰면 1~65535여야 하고 빈 포트(`host:`)는 거절합니다. Rust `iris-client`는 IPv6 zone(`[fe80::1%25eth0]`)도 거절합니다. 끝의 `/`만 제거하고 `/tenant/iris` 같은 deployment prefix는 보존합니다. 실제 요청 URL에는 고정 API route를 prefix 뒤에 한 번 붙이지만 HMAC canonical target은 계속 `/reply` 같은 API route만 사용합니다.

```go
c, err := iris.NewClient(
    iris.WithBaseURL("https://iris-host:3001"),
    iris.WithBotToken(botToken),
    iris.WithTransport(iris.TransportH3),
    iris.WithH3CACertFile("/run/iris/h3-ca.crt"),
    iris.WithH3ServerName("iris-host"),
)
defer c.Close()
```

지원 transport 값은 `iris.TransportH3`(`h3`)와 `iris.TransportHTTP1`(`http1`)뿐이고 이전 별칭은 거절합니다.
소비자가 기동 시 설정 값을 검증할 때는 `iris.ParseTransport(value)`로 SDK와 같은 어휘를 씁니다(앞뒤 공백과
대소문자 무시, 빈 값 거절). `http1`은 Iris HTTP/1 listener가 처리하는 loopback의 `GET /health`·`GET /ready`
probe 전용입니다. SDK가 만든 `http1` transport는 loopback이 아닌 host면 생성 시 거절하고, 그 밖의 route는
서명된 본문을 평문으로 내보내기 전에 `iris.ErrNotSent`로 거절합니다. 테스트에서 임의 HTTP 서버를 붙이려면
`WithHTTPClient`로 호출자 소유 transport를 넘깁니다.

운영 환경에서 H3 egress 대상을 Base URL host로 제한하려면 DNS allowset을 TTL마다 갱신하는 `WithH3DialGuardForBaseURL`을 사용할 수 있습니다. 만료 시 stale allowset이 **허용**하는 dial은 즉시 통과하고 refresh는 뒤에서 끝납니다. stale allowset이 **거부**하는 dial만 그 refresh 결과를 기다렸다 한 번 더 판정하므로, host의 IP가 바뀌어도 TTL 경계의 요청이 egress 거부로 희생되지 않습니다. 어느 경우든 동시 dial은 하나의 refresh를 공유하며, allowset이 아직 유효한 동안의 거부는 DNS를 조회하지 않고 즉시 반환합니다. dial의 context가 먼저 취소되면 기다리지 않고 거부합니다. 초기 DNS 해석에 실패하면 guard를 만들지 않고 오류를 반환합니다. 엉뚱한 host를 allowlist하지 않도록 `WithH3DialGuardForBaseURL`과 `WithBaseURL`에는 반드시 동일한 Base URL을 전달해야 합니다.

```go
baseURL := "https://iris-host:3001"
dialGuard, err := iris.WithH3DialGuardForBaseURL(
    ctx,
    baseURL,
    iris.WithH3DialGuardTTL(time.Minute),
    iris.WithH3DialGuardResolveTimeout(5*time.Second),
    iris.WithH3DialGuardLogger(logger),
)
if err != nil {
    return err
}
c, err := iris.NewClient(
    iris.WithBaseURL(baseURL),
    iris.WithBotToken(botToken),
    iris.WithH3CACertFile("/run/iris/h3-ca.crt"),
    dialGuard,
)
```

직접 정책을 구현해야 하는 경우 dial context와 대상 IP를 받는 `WithH3DialGuard`를 사용할 수 있습니다. guard가 에러를 반환하면 연결은 시도되지 않고, 반환 오류는 `iris.ErrNotSent`와 그 guard 에러를 감싸므로 `errors.Is`로 식별할 수 있습니다. 이 거부는 자동 재시도하지 않습니다. guard를 설정하면 빈 IP나 unspecified 주소(`0.0.0.0`, `::`)로 풀린 대상은 guard를 부르기 전에 `iris.ErrNotSent`로 거절하며, 이 거부도 자동 재시도하지 않습니다.

### 2. 서명 비밀키

SDK가 호출하는 Iris 보호 라우트는 모두 BotControl 역할이므로 bot-control 자격 하나로 서명합니다.
Iris의 Inbound 역할(`/config*`)은 SDK가 호출하지 않아 그 비밀키를 받지 않으며, 역할 사이 폴백이 없는
Iris 쪽 계약은 그대로입니다. `Ping`이 쓰는 `GET /ready`는
Iris의 인증 없는 route라 서명하지 않습니다.

```go
c, err := iris.NewClient(
    iris.WithBaseURL("https://iris-host:3001"),
    iris.WithH3CACertFile("/run/iris/h3-ca.crt"),
    iris.WithBotToken(botControlToken), // BotControl 역할
)
```

### 3. 웹훅 핸들러 설정 (Webhook Handler Configuration)

```go
import (
    "github.com/park285/iris-client-go/adapters/valkeydedup"
    "github.com/park285/iris-client-go/v6/webhook"
)

handler, err := webhook.NewDurableHandler(inboxRuntime,
    webhook.WithWebhookToken(webhookSecret),          // 필수
    webhook.WithNonceStore(valkeydedup.NewNonceStore(valkeyClient)),
    webhook.WithNonceTimeout(200 * time.Millisecond), // nonce 저장소 왕복 상한
    webhook.WithAdmitTimeout(200 * time.Millisecond), // durable commit 상한
    webhook.WithMaxBodyBytes(1 << 20),                // 최대 요청 크기 (1MB)
    webhook.WithContext(ctx),                         // 수명 context의 값만 물려받고 취소는 물려받지 않음
    webhook.WithMetrics(myPrometheusAdapter),
    webhook.WithWebhookLogger(slog.Default()),
)
```

* 웹훅 메시지 스키마(`webhook.Message`/`webhook.MessageJSON`)와 생성자·옵션은 모두 `webhook` 패키지에 있으며 `iris` 패키지는 웹훅 생성자를 두지 않습니다. `NewDurableHandler`는 nil admitter를 옵션 실행 전에 거절하고, 옵션을 순서대로 한 번 적용한 뒤(같은 옵션은 마지막 값) 인증·nonce 설정을 검증하고 활성화합니다. `WithWebhookToken`이 비면 생성이 실패합니다. 0 이하의 timeout·크기는 기본값으로 정규화합니다.
* optional `sourceCreatedAtMs`는 `WebhookRequest.SourceCreatedAtMS`로 decode되고 `MessageJSON.SourceCreatedAtMS`까지 그대로 전달됩니다. 값은 원본 Kakao row의 초 단위 시각을 millisecond로 표현한 계측 입력이며 message identity나 ordering key가 아닙니다.
* 메시지 순서와 실행은 소비자의 durable inbox가 소유합니다. handler는 in-memory 큐나 scheduler를 두지 않습니다.

---

## 현재 공개 계약

- Webhook body의 `messageId`와 `X-Iris-Message-Id`는 모두 필수이고 같은 값이어야 합니다.
  `WebhookMention.userId`는 비어 있지 않은 문자열만 받습니다.
- `webhook.Message`의 본문과 방 정본은 `Msg`·`Room`입니다. `MessageJSON`은 식별자와
  이벤트 metadata만 담습니다. `NewMessageContext(msg).RoomID()`도 이 정본을 읽습니다.
- inbox 저장 형식은 Iris 원본 webhook 본문이며 `webhook.DecodeMessage`로 복원합니다.
- SDK는 환경 변수를 읽지 않습니다. 모든 설정과 비밀키는 옵션으로 받습니다.
- Iris가 반드시 거절하는 요청(인증 전 `400`인 decode query key 반복, 판별되지 않거나 허용되지 않는
  이미지 content type)은 SDK가 서명·전송 전에 오류로 끝냅니다.
- **v5 전환:** 기동 epoch 인증을 지원하는 Iris와 `/v5` SDK 소비자를 함께 전환합니다. epoch 없는
  보호 요청과 구형 서버로의 인증 fallback은 지원하지 않습니다. 아래 v4 당시의 threadScope
  전환 조건도 과거 버전에서 업그레이드할 때 계속 적용됩니다.
- **배포 순서:** v4는 `WithThreadScope`를 삭제해 reply에 `threadScope`를 보내지 않습니다. v4 소비자는
  semantic hash의 `threadScope`를 정규화한 Iris를 먼저 배포한 뒤에만 배포합니다. 그럴 수 없으면
  hololive·chat-bot-go-kakao의 reply outbox를 drain한 뒤 배포합니다. 정규화 전 Iris에서 이전 SDK가
  `threadScope` 2로 admit한 미종결 `clientRequestId`를 v4가 생략해 재전송하면 `CLIENT_REQUEST_ID_PAYLOAD_MISMATCH`가 됩니다.

## Iris wire 상수

소비자가 KakaoTalk·Iris wire 값을 리터럴로 복제하지 않도록 다음 상수를 공개합니다. 값의 정본은 Iris
코드·테스트입니다.

| 상수 | 값 | 정본 |
|---|---|---|
| `webhook.MessageTypeText`·`MessageTypePhoto`·`MessageTypeFile`·`MessageTypeReply`·`MessageTypeMultiPhoto` | `"1"`·`"2"`·`"18"`·`"26"`·`"27"` | Iris webhook payload와 참조 context |
| `webhook.RoomTypeDirectChat`·`RoomTypeMultiChat` | `"DirectChat"`·`"MultiChat"` | Iris read model room type |
| `webhook.OpenChatRoomTypePrefix` | `"O"` | 오픈채팅 room type 접두(예: `OD`, `OM`) |
| `webhook.MaxReferencedImages`·`MaxReferencedImageURLBytes` | `10`·`2048` | Iris `referenced_context/images.rs` |
| `iris.ReplyAdmissionRetention` | `168h` | Iris `DEFAULT_REPLY_ADMISSION_RETENTION` |
| `iris.ReplyAutomaticReplayHorizon` | `144h`(보존 − `iris.ReplyReplayHorizonMargin` `24h`) | 저장된 `clientRequestId`로 자동 재발송을 허용하는 상한 |

---

## 라이브러리 구조 (Directory Layout)

```text
iris/              # SDK Facade - 외부 노출용 엔트리 포인트 (NewClient, ParseTransport 등)
webhook/           # durable WebhookHandler, DecodeMessage와 메시지 스키마 정의
webhooksign/       # Webhook signature v3 요청 header 생성 helper
adapters/valkeydedup/  # 독립 Go 모듈: Valkey 기반 webhook HMAC nonce store
internal/client/   # transport/signing/multipart/query/common 내부 구현
iris-client/       # Rust 크레이트: 클라이언트, webhook 수신·검증, webhooksign
```

---

## 라이선스 (License)

Apache License 2.0 — [LICENSE](LICENSE)
