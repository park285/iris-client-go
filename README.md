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
소비자는 Git 커밋을 고정해 의존합니다.

```toml
[dependencies]
iris-client = { git = "https://github.com/park285/iris-client-go.git", rev = "<커밋 SHA>" }
```

| Go | Rust |
|---|---|
| `iris.NewClient`와 옵션 | `iris_client::Client::builder()`의 `base_url`, `bot_token`, `transport`, `timeout`, `reply_retry`, `h3_ca_cert_file`, `h3_server_name`, `h3_dial_guard`, `transport_metrics` |
| `iris.NewH3DialGuardForBaseURL` | `iris_client::BaseUrlDialGuard::new` |
| `webhook.NewDurableHandler`, `webhook.DecodeMessage`, `webhook.MessageContext` | `iris_client::webhook::Handler::builder`, `decode_message`, `MessageContext` |
| `webhooksign.SignRequest` | `iris_client::webhooksign::sign_request` |

전송은 quinn·h3 기반 HTTP/3이고 TLS 공급자는 ring 하나입니다. HTTP/1은 loopback `GET /health`·`/ready`
probe 전용입니다. 인증 epoch 발견과 갱신, 429 재시도, client request ID 충돌과 재발급, 16 MiB 응답 한도,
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
- 요청에 `Accept-Encoding`·`User-Agent`를 넣지 않고, 로그는 `tracing`으로 남깁니다.
- webhook `Handler::handle`은 HTTP 상태 코드를 돌려주며 응답 작성은 호출자 서버가 맡습니다. UTF-8이 아닌 헤더 값은 없는 값으로 봅니다.
- `HttpError`에는 공개 생성자가 없고, `TransportMetrics`는 모든 메서드를 구현해야 합니다.

`make rust`는 `cargo fmt` 검사, clippy 게이트(`scripts/ci/cargo-clippy-gate.py`), `cargo test --workspace --locked`를
실행합니다. clippy에는 파일 길이 lint가 없으므로, clippy 게이트가 무시 대상이 아닌 `.rs` 파일이 800줄을 넘을 때도 실패로 돌립니다.
이 한도는 shared-go와 두 봇의 Go 린트 `file-length-limit`과 같습니다. `make rust-audit`는 `cargo audit`와 `deny.toml` 기준의 `cargo deny`를 경고까지 실패로 돌립니다.
두 대상은 pre-push 게이트(`scripts/ci/pre-push-gate.sh`)에 포함됩니다. CI는 `make rust`를, security 워크플로는 `make rust-audit`를
실행합니다. 태그 release 게이트(`scripts/ci/release-gate.sh`)는 Go 모듈만 검사합니다.

## Rust 크레이트 (kakaoformat)

`kakaoformat/`은 shared-go `pkg/kakaoformat`을 옮긴 크레이트로, 봇이 KakaoTalk 평문으로 보낼 Markdown을 렌더합니다.
iris-client와 같은 작업공간·툴체인을 쓰며, 소비자는 같은 방식으로 Git 커밋을 고정해 의존합니다.

| Go | Rust |
|---|---|
| `kakaoformat.Render` | `kakaoformat::render` |
| `kakaoformat.EscapeMarkdown` | `kakaoformat::escape_markdown` |
| `kakaoformat.CodeRanges` | `kakaoformat::code_ranges`(입력을 빌리는 `CodeRange`) |
| `kakaoformat.IsOpenChat` | `kakaoformat::is_open_chat` |

파서는 pulldown-cmark 0.13.6(기본 기능 끔)입니다. goldmark와 다르게 해석하는 구문은 파싱 전에 입력을 고쳐 Go 결과에 맞춥니다.
`kakaoformat/testdata/go-oracle.jsonl`은 Go 구현이 만든 렌더·이스케이프·코드 범위 기록 6,679건이고, 시험이 모든 기록의 일치를 확인합니다.
기록은 Go 시험의 문자열, 무작위 입력, 그리고 무작위 입력의 불일치를 줄여 만든 회귀 입력으로 구성됩니다.
두 봇(chat-bot-go-kakao, hololive-bot) 소스의 문자열 상수 55,965개도 모두 Go와 같게 렌더됩니다.

수정에 쓰지 않은 새 무작위 입력 13,539건에서는 69건(0.51%)이 아직 Go와 다르게 렌더됩니다. 지금까지 관찰한 차이는 다음 범주입니다.

- 각주 정의의 `]:` 바로 뒤에 탭이 오는 입력
- 탭이나 네 칸 이상으로 들여쓴 줄이 문단·목록·표 경계에 걸리는 입력
- 줄바꿈이 아닌 단독 `\r`이 코드 스팬·코드 블록·목록 표지와 맞닿은 입력, 코드 스팬 안의 CRLF
- 리터럴 URL 바로 뒤의 강조 구분자가 URL 앞의 구분자와 짝을 이루는 입력
- `[^1]:[^1][a]`, `[^a]()`처럼 각주 참조 모양이 링크와 겹치는 입력
- 표 구분 행 뒤에 setext 밑줄(`=`)이나 이스케이프된 `|`가 오는 표 경계
- 체크박스 바로 뒤의 역슬래시 줄바꿈이나 강조 구분자
- `~~`와 `*` 구분자가 섞여 중첩되는 입력
- 목록 항목 안 펜스 코드 블록의 공백만 있는 줄
- 닫기가 막힌 `_`(`.`·`(` 다음 영숫자 앞)가 여는 구분자로 쓰이는 입력

Go 구현과 다른 점은 다음과 같습니다.

- 코드 스팬과 `*\u{200b}` 같은 보존 표지를 자리표로 바꿨다가 되돌릴 때, Go는 보존 표지 뒤에 `CODE0` 같은 글자가 오면 두 자리표를
  섞어 읽어 사용자 영역 문자(U+E000 부근)를 출력에 남깁니다. Rust는 자리표를 종류별로 통째로 건너뛰어 입력 글자를 그대로 되돌립니다.
- 블록과 인라인 중첩이 128단계를 넘으면 렌더하지 않고 입력을 그대로 돌려줍니다. 렌더러가 재귀하므로 스택이 넘치지 않게 막은 것이며,
  목록은 목록과 항목이 한 단계씩 차지해 약 63단계까지 렌더합니다. Go는 깊이 제한 없이 렌더합니다.
- 입력에 없는 사용자 영역 문자 둘을 고를 수 없거나 입력이 `⸺`·`⸻`·`꙳`·`⸿`를 모두 담으면 렌더하지 않고 입력을 그대로 돌려줍니다.
  입력에 폼 피드(`\x0c`)가 있으면 단독 `\r`을 줄바꿈과 구분하는 보정을 하지 않으므로, 단독 `\r`이 섞인 입력은 Go와 다르게 렌더될 수 있습니다.

링크 글자와 주소가 대소문자만 다를 때 주소만 남기는 판정은 Go `strings.EqualFold`와 같은 단순 대소문자 접기를 씁니다(`ς`·`σ`, `ſ`·`s`는 같고
`İ`·`i`, `ı`·`i`는 다름). 짝 없는 `~~`가 많은 입력도 선형 시간에 렌더합니다(release 빌드에서 `~~a ` 25,000번 반복 19 ms, 100,000번 반복 72 ms).

## Rust 크레이트 (jsonv)

`jsonv/`는 Go `encoding/json/jsontext`와 같은 판정으로 JSON을 읽고 쓰는 값 모델입니다. 중복 이름, 잘못된 UTF-8,
외톨이 서로게이트, 제어 문자, 뒤따르는 값, 128단계를 넘는 중첩을 거부하고, 숫자 표기를 보존합니다. 객체 멤버는 JavaScript 속성 순서를 따라
배열 색인 모양의 이름(`"0"`, `"10"`)을 수 크기 순으로 앞에 두고, 나머지 이름은 입력 순서를 지킵니다.
iris-console gateway에서 옮겼고, `iris-client`는 serde로 디코딩하기 전에 이 파서로 본문을 검증합니다.

## Rust 크레이트 (iris-h3)

`iris-h3/`는 shared-go `transport/h3`를 대신할 HTTP/3 계층이며, 지금은 `iris-client`가 이 위에서 동작합니다. TLS 1.3과 ring 공급자, ALPN `h3` 확인을 고정하고,
QUIC 설정은 호출자가 `QuicSettings`로 정합니다(`QuicSettings::STACK`은 shared-go와 같은 초기 패킷 1200바이트,
keep-alive 10초, idle 60초).

| shared-go `transport/h3` | Rust |
|---|---|
| `NewClient`, `ClientOptions` | `iris_h3::client_config` + `Client::new(config, ClientOptions)`. 출처 하나에 연결 하나를 재사용하고, GOAWAY·`H3_REQUEST_REJECTED`로 처리되지 않은 요청은 새 연결로 한 번 다시 보냅니다. 응답 본문 `RecvBody`는 `http_body::Body`를 구현합니다. |
| `NewServerWithTLSConfig`, `NewCertificateReloader` | `Server::bind(&ServerOptions)` + `serve(handler, shutdown)` |
| `runtime/httpserver.WithBodyReadTimeout` | `ServerOptions::body_read_timeout`. 기한이 지나면 본문 읽기가 `Kind::TimedOut`으로 실패합니다. |

handler는 `http::Request<RequestBody>`를 받아 `http::Response<Bytes>`를 돌려주며, `RequestBody`는 `http_body::Body`입니다.
응답에 `Content-Length`가 없으면 본문 길이로 채웁니다(1xx·204·304 제외). 1xx·204·304 응답과 HEAD 요청의 응답에는
handler가 본문을 돌려줘도 보내지 않으며, HEAD 응답의 `Content-Length`는 같은 본문의 길이입니다. 요청 헤더 한도는 Go와 같은 1 MiB입니다.
`shutdown`이 끝나면 새 연결을 받지 않고 연결마다 GOAWAY를 보낸 뒤, 진행 중인 요청을 마치고 클라이언트가 연결을 닫기를
`drain_timeout`까지 기다렸다가 남은 연결을 닫습니다. 닫은 뒤 상대가 종료 알림을 받도록 기다리는 시간도 최대 `drain_timeout`이므로,
종료는 길게는 `drain_timeout`의 두 배가 걸립니다. quic-go 클라이언트는 GOAWAY를 받으면 연결을 닫아 곧바로 끝나지만(측정 84 ms),
`iris_h3::Client`(h3 0.0.8)는 GOAWAY를 기록만 하고 연결을 닫지 않으므로, 이 클라이언트가 연결을 쥐고 있으면 종료가 `drain_timeout`만큼
걸립니다(측정: `drain_timeout` 5초에서 5.08초). `drain_timeout`은 서비스 정지 제한 시간보다 짧게 잡습니다. 인증서는 `reload_interval`(Go 기본값은 `DEFAULT_RELOAD_INTERVAL`, 30초)마다
다시 읽고, 읽기·해석·키 불일치에 실패하면 이전 인증서를 유지하며 같은 오류는 한 번만 경고합니다.

Go 구현과 다른 점은 다음과 같습니다.

- CA 묶음에 든 인증서를 서버가 그대로 내밀면, Go `crypto/x509`처럼 발급자 확인 없이 이름·유효 기간·서버 용도(EKU)만 확인하고 신뢰합니다. 배포가 `HEALTHCHECK_CA_CERT_FILE`에 서버 leaf 인증서를 지정하는 방식이 이 규칙에 기댑니다. 다른 인증서는 webpki 검증을 거치며, `Roots::from(Arc<RootCertStore>)`로 만든 신뢰 목록(시스템 저장소 등)은 webpki 검증만 씁니다.
- 클라이언트 인증서(mTLS)와 시스템 신뢰 저장소 기본값은 옮기지 않았습니다. 지금 이를 쓰는 소비자가 없으며, CA는 호출자가 `parse_roots`로 넘깁니다.
- 인증서 재적재는 TLS 핸드셰이크 안에서 하지 않고, `serve`가 항상 띄우는 재적재 작업이 맡습니다.
- 호출별 `context`와 요청 전체 제한 시간은 없습니다. 호출자가 future를 drop하거나 `tokio::time::timeout`으로 감쌉니다.
- `reload_interval`이 0이거나 `body_read_timeout`이 `Some(Duration::ZERO)`이면 `Server::bind`가 `Kind::Config`로 거절합니다. Go는 0 이하를
  기본값(30초)과 제한 없음으로 읽으므로, 옮길 때 기본값은 `DEFAULT_RELOAD_INTERVAL`로, 제한 없음은 `None`으로 넘깁니다.
- 요청한 쪽이 스트림을 끊거나 연결이 닫혀도 handler future는 취소되지 않고 끝까지 실행됩니다. 종료 중에는 `drain_timeout`이 지나면 중단됩니다.
  quic-go는 이때 요청 `Context`를 취소하므로, 오래 걸리는 handler는 `tokio::time::timeout`으로 감쌉니다.

## Rust 크레이트 (healthprobe)

`healthprobe/`는 shared-go `transport/healthprobe.RunMain`을 옮긴 컨테이너 상태 확인 명령입니다. 봇의 상태 확인 바이너리는
일반 `fn main`에서 `ExitCode::from(healthprobe::run_main(&args, &mut stdout, &mut stderr))`를 돌려줍니다. `run_main`은 자체
current-thread tokio 런타임을 띄우므로 이미 도는 tokio 런타임 안에서 부르면 패닉합니다.

Go와 같은 점은 다음과 같습니다.

- 인자 형식 `<url> [url...]`, `--api-key-env <env> <url> [url...]`, `--body <url>`, `--body-api-key-env <env> <url>`과 사용법 문구,
  종료 코드(성공 0, 실패 1, 사용법·빈 환경 변수 이름 2)가 같습니다.
- 여러 URL은 동시에 확인하고, 첫 실패가 나머지를 취소합니다. 명령 전체는 4초 안에 끝나며(이름 풀이가 멈춰도 기다리지 않음), 응답 본문은 64 KiB까지 읽습니다.
- `http` 대상의 호스트 이름이 여러 주소로 풀리면 차례로 접속을 시도합니다.
- API 키는 `X-API-Key` 헤더로 보내고, `http`는 HTTP/1.1, `https`는 `iris-h3` 위의 HTTP/3로 확인합니다.
  `HEALTHCHECK_CA_CERT_FILE`과 `HEALTHCHECK_SERVER_NAME`의 뜻도 같습니다.
- stderr 문구는 `check <url>: fetch URL: <url> status: 404`처럼 같은 형식이고, 전송 오류의 세부 문구만 Rust 오류 문구입니다.

Go 구현과 다른 점은 다음과 같습니다. 같은 인자·환경 21가지로 Go와 Rust를 함께 돌려, 아래 두 경우 말고는 종료 코드와 stdout이
같음을 확인했습니다.

- 리다이렉트를 따라가지 않고 3xx를 실패로 봅니다. 상태 확인 경로는 리다이렉트하지 않습니다.
- `https`에는 `HEALTHCHECK_CA_CERT_FILE`이 필요합니다(시스템 신뢰 저장소를 쓰지 않음).
  `HEALTHCHECK_CLIENT_CERT_FILE`·`HEALTHCHECK_CLIENT_KEY_FILE`이 설정되어 있으면 클라이언트 인증서를 보내지 않고 오류로 알립니다.

## Rust 크레이트 (workercontract)

`workercontract/`는 shared-go `pkg/workercontract`(Stack Worker Contract v1)를 옮긴 크레이트입니다. 프로필 적재와 해시,
작업자별 설정 해석, 프로필 파일 감시, 큐 표본 수집, 진단 봉투(`GET /diagnostics/workers`)와 Prometheus 계열을 맡습니다.
계약 고정 자료는 shared-go와 같은 파일을 `workercontract/testdata/stack-worker-contract/v1/`에 둡니다.

| shared-go `workercontract` | Rust |
|---|---|
| `LoadProfileFromEnv`, `LoadProfileFile`, `Identity` | `load_profile_from_env`, `load_profile_file`, `Identity` |
| `DecodeWorkerSettingsSet` | `LoadedProfile::decode_settings(\|set\| ...)`. 닫힘 안에서 `set.decode::<T>("worker")`로 작업자마다 한 번씩 꺼내며, 꺼내지 않은 작업자가 남으면 실패합니다. |
| `NewProfileFileChecker`, `Run` | `ProfileFileChecker::new`, `run` |
| `NewQueueSampler`, `Sample`, `Run` | `QueueSampler::new`, `sample`, `run` |
| `NewRegistry`, `Register`, `Seal` | `RegistryBuilder::new`, `register`, `seal` → `Registry` |
| `Registry.Diagnostics`, `Metrics`, `Handler` | `Registry::diagnostics`, `metrics`, `response`(`http::Response<Bytes>`) |
| `WritePrometheus`, `ShapeProblems`, `Counters`, `ExecutorTracker` | `write_prometheus`, `shape_problems`, `Counters`, `ExecutorTracker` |

`ProfileFileChecker::run`과 `QueueSampler::run`은 끝나지 않는 반복이므로 호출자가 작업으로 띄우고 종료할 때 멈춥니다.

`load_profile_from(identity, lookup)`은 `STACK_WORKER_PROFILE_FILE`·`STACK_WORKER_PROFILE_SOURCE_FILE`을 프로세스 환경 대신 호출자가 준
조회 함수(`ProfileLookup`)로 읽습니다. 프로세스 환경을 바꾸지 않는 `envutil::Env` 스냅샷에서 dotenv로 정한 경로를 쓸 때 사용하며,
Go `LoadProfileFromEnv`가 dotenv 적재 뒤 환경을 읽는 순서와 같은 결과를 냅니다. 판정은 `load_profile_from_env`와 같습니다.

Go와 같은 점은 다음과 같습니다. 고정 자료 19건과 변형 73건, 모두 92건을 Go와 Rust에 함께 넣어 아래 한 건 말고는 적재 판정과
해시가 같음을 확인했습니다. 같은 등록 상태에서 진단 봉투가 같고 Prometheus 출력 171줄이 숫자 값까지 같았으며, 프로필 파일 감시의
오류 코드도 없는 파일·심볼릭 링크·디렉터리·FIFO·`/dev/null`·권한 없는 파일·정규 파일 아래 경로·빈 파일·BOM·크기 초과 등 14가지 경로에서 같았습니다.

- 프로필은 64 KiB 이하의 정규 파일만 `O_NOFOLLOW|O_NONBLOCK`으로 열어 읽고, BOM·중복 이름·뒤따르는 값·모르는 필드·
  `1.0`이나 `1e0` 같은 정수 토큰·빠진 nullable 필드·작업자 집합 불일치·객체 자리의 배열을 거부합니다. 해시는 읽은 바이트의 SHA-256입니다.
- 진단 봉투의 필드와 명시적 `null`, 32초 초과 시 `queue_snapshot_stale`, 응답 코드(모두 현재일 때 200, 아니면 503)가 같습니다.
- Prometheus 계열 20개의 이름·도움말·형식·라벨이 같고, 카운터는 기동 때부터 0 값으로 나옵니다.

Go 구현과 다른 점은 다음과 같습니다.

- 봉투와 라벨의 `runtime`은 항상 `rust`입니다. Go에서 옮겨 온 서비스는 시계열의 `runtime` 라벨이 `go`에서 `rust`로 바뀝니다.
- 지표 값은 `MetricValue`(`Flag`·`Count`·`Seconds`)로 두고 소수로 씁니다. Go는 `1.7871264e+09`처럼 지수로 쓰는 값이 있지만 수는 같습니다.
- 설정 해석은 꺼낸 값을 다시 직렬화해 원본과 키 집합·객체와 배열 구분을 재귀로 비교하므로, 설정 형식은 `Deserialize`와 `Serialize`를 함께
  구현하고 `skip_serializing_if`를 쓰지 않습니다. `null`은 `Option` 필드만 받지만, `serde_json::Value` 필드는 `null`도 받습니다(Go의 `any`는 거부).
- settings 안의 유한하지 않은 수(`1e400`)를 Go는 설정 해석 때, Rust는 프로필 적재 때 거부합니다.
- 다시 직렬화한 배열의 항목 수가 원본과 다르면 거부합니다. `BTreeSet` 같은 집합 필드에서 같은 항목이 합쳐지는 경우이며, Go에는 집합 형식이 없습니다.
- 등록은 `seal`이 `Registry`를 돌려주는 형태라 봉인 전 조회와 봉인 뒤 등록이 없습니다. `SettingsValidated`·`Runtime` 필드는 없고,
  큐 표본은 생성자로만 만들어 음수 깊이 같은 잘못된 값을 표현할 수 없습니다.

## Rust 크레이트 (sqlitedb)

`sqlitedb/`는 shared-go `sqlite/sqlitedb`를 옮긴 크레이트입니다. 데이터베이스 파일 하나를 쓰기 연결 하나와 읽기 연결 풀로 열고,
쓰기 순서 관문(우선 쓰기 먼저), 마이그레이션 원장, 주기적 WAL 체크포인트와 통계 갱신, 유휴 연결 정리를 맡습니다. 엔진은
rusqlite 0.43.0 `bundled`의 SQLite 3.54.1로, Go 드라이버(ncruces go-sqlite3 v0.38.1)와 같은 판입니다.

| shared-go `sqlitedb` | Rust |
|---|---|
| `Open`, `Attach`, `Options`, `Close` | `Db::open`, `Db::attach`, `Options`, `Db::close` |
| `LoadMigrations`, `Migrate` | `Migration::new(이름, include_str!(...))` 목록과 `Db::migrate` |
| `WriteTx`, `WithWritePriority`, `ErrCommit` | `Db::write(WriteOptions { priority, deadline }, \|tx\| ...)`, `Priority::High`, `WriteError::CommitUnknown` |
| `Reader()` | `Db::read(\|connection\| ...)`. 닫힘의 오류 형식은 `From<sqlitedb::Error>`를 구현하며, `rusqlite::Error`는 `?`로 `sqlitedb::Error`가 됩니다. |
| `MustQuery` | `include_str!` |

`Db::write`의 결과는 넷으로 나뉩니다. `NotStarted`는 관문이나 `BEGIN`에서 멈춰 실행하지 않은 경우, `Aborted(E)`는 닫힘이 돌려준
오류로 되돌린 경우, `Expired`는 닫힘은 끝났지만 기한이 지나 되돌린 경우, `CommitUnknown`은 `COMMIT`이 실패해 결과를 모르는 경우입니다.
기한은 관문 대기, SQLite 잠금 대기(busy timeout을 남은 시간으로 줄임), 닫힘 안의 문장 실행(진행 처리기로 중단)을 함께 묶고,
쓰기가 끝나면 해제되어 다음 쓰기에 남지 않습니다. 기한이 이미 지났으면 Go처럼 닫힘을 부르지 않고 `NotStarted`로 끝납니다.
기한 때문에 문장이 중단되면 SQLite가 트랜잭션을 되돌리고 그 문장은 `ErrorCode::OperationInterrupted` 오류를 냅니다. 닫힘이 이 오류를 돌려주면
`Aborted(E)`로, 오류를 삼키고 `Ok`를 돌려주면 `Expired`로 끝납니다. 중단 뒤 닫힘이 실행한 문장은 커밋되지 않습니다(닫힘이 끝날 때까지 커밋 훅이 커밋을 거부).
`Db::close`는 백그라운드 정비를 멈추고(관문을 기다리던 정비는 버림) 우선 관문을 얻은 뒤 닫습니다. `close` future를 중간에 버려도 닫기는 별도 작업에서 끝까지 진행됩니다.

Go와 같은 점은 다음과 같습니다. 같은 파일을 Go와 Rust가 번갈아 열어 아래 동작이 같음을 확인했습니다.

- 마이그레이션 원장의 순번·이름·SHA-256과 drift·모르는 마이그레이션 판정. 한쪽이 적용한 원장을 다른 쪽이 그대로 이어 씁니다.
- 현재 Go 구현을 쓰는 소비자의 실제 마이그레이션 3개를 각각 적용한 스키마와 원장, 그 소비자들의 쿼리 230개 준비 결과(모두 성공).
- `<경로>.lock`의 flock 소유 배타(양방향), 상대 런타임이 소유한 파일에 attach해서 쓴 값, 디렉터리 0700·잠금 파일 0600·데이터베이스와 WAL·SHM 0644.
- 옵션 판정 12건 가운데 11건(아래 busy timeout 상한만 다름). 쓰기 연결 설정(WAL, `synchronous=FULL`, `foreign_keys`, `journal_size_limit`,
  `busy_timeout`)과 그 확인, 읽기 연결의 `query_only`, `PRAGMA optimize` 값, 주기 체크포인트(PASSIVE)와 닫을 때의 TRUNCATE,
  이 프로세스의 읽기가 남았을 때의 `CheckpointIncomplete`는 Go 시험 25개의 동작을 옮긴 시험으로 고정했습니다.

Go 구현과 다른 점은 다음과 같습니다.

- 마이그레이션 목록은 디렉터리를 읽지 않고 호출자가 넘기므로, 이름이 `.sql`로 끝나고 이름 순으로 정렬되어 있어야 합니다.
  Go `LoadMigrations`가 디렉터리 순서로 보장하던 조건입니다.
- 닫힘이 끝난 뒤 기한이 지난 쓰기를 Go는 커밋 실패(`ErrCommit`)로 알리지만, Rust는 되돌린 뒤 `Expired`로 알립니다. 쓰기 future를
  중간에 버리면 관문 대기 중에는 시작하지 않고, 실행 중에는 끝까지 실행되며 호출자는 결과를 받지 못합니다. 결과가 필요하면 기한을 씁니다.
- `close`를 두 번 부르면 두 번째는 `Error::Closed`를 돌려줍니다. Go는 첫 번째 결과를 다시 돌려줍니다.
- busy timeout은 1 ms 이상 `i32::MAX` 밀리초 이하만 받습니다. Go는 더 긴 값을 옵션에서 받은 뒤 쓰기 연결 설정 확인에서 실패합니다.
- 모든 연결이 큰따옴표 문자열 리터럴을 거부합니다. Go 드라이버 빌드(`SQLITE_DQS=0`)와 같은 동작을 연결 설정으로 맞췄습니다.
- 엔진 빌드 옵션이 다릅니다. Go 빌드에만 수학 함수, `generate_series`, `decimal`·`ieee754`·`uuid`·`regexp`·`base64` 함수와
  `LIKE_DOESNT_MATCH_BLOBS`·`STRICT_SUBTYPE`이 있고, FTS·R-Tree·`dbstat`은 Rust 빌드에만 있습니다.
- 공개 `Checkpoint`와 `Writer()`·`Reader()`의 원시 풀 접근은 두지 않았습니다. 이를 부르는 소비자 코드가 없습니다.

## Rust 크레이트 (retry)

`retry/`는 shared-go `pkg/backoff`의 지수 대기 계산과 `pkg/retry`의 재시도 루프를 옮긴 크레이트입니다.

| shared-go | Rust |
|---|---|
| `backoff.ComputeExponentialBackoff(attempt, base, max, jitter)` | `retry::exponential_backoff(attempt, base, max_interval, jitter)` |
| `retry.WithRetry(ctx, RetryOptions{...}, fn)` | `retry::with_retry(&RetryOptions { .. }, \|\| async { ... })` |

`RetryOptions`는 `max_attempts`, `base_delay`, `max_delay`, `jitter`, `should_retry`, `delay_override`, `on_retry`를 받습니다.
대기 시간은 시도마다 두 배로 늘고, 덮어쓰기를 적용한 뒤 `max_delay`로 자릅니다. `on_retry`는 실패한 시도 번호(1부터)와 오류, 대기 시간을 받습니다.
jitter는 상한을 적용한 뒤 `[0, jitter)` 범위에서 더하므로 결과가 `max_interval`을 넘을 수 있고, 최댓값에서 포화합니다.
대기는 `tokio::time::sleep`이고 취소는 future를 drop해 이뤄집니다. 대기가 0이면 Go처럼 타이머 없이 곧바로 다시 시도합니다. 대기 계산 504가지, 재시도 사례 192가지(시도 횟수, 성공 시점,
`should_retry` 거절, 덮어쓰기, 상한), jitter 범위 5가지를 Go 구현과 대조해 모두 같았습니다.

Go 구현과 다른 점은 다음과 같습니다.

- 상한 없음은 `None`입니다(Go는 0). `Duration`에는 음수가 없으므로 Go의 음수 덮어쓰기 오류가 없습니다.
- 마지막 오류를 감싸지 않고 그대로 돌려줍니다. Go는 `ShouldRetry`가 거절한 오류를 `retry aborted by ShouldRetry predicate`로 감쌉니다.
- 대기 함수 주입(`Sleep`)은 없고, 시험은 tokio의 멈춘 시계(`start_paused`)로 합니다.

## Rust 크레이트 (httputil)

`httputil/`은 shared-go `pkg/httputil`에서 소비자 둘이 함께 쓰는 두 기능만 옮겼습니다.

| shared-go `httputil` | Rust |
|---|---|
| `ConstantTimeStringEqual` | `httputil::constant_time_eq` |
| `ReadAllLimited`, `ErrResponseBodyTooLarge` | `httputil::read_limited(body, limit)`, `ReadError::TooLarge` |

`read_limited`는 `http_body::Body`를 한도까지 모으고, 한도를 1바이트라도 넘으면 `TooLarge { limit }`로 끝냅니다. `size_hint`로 길이를
알리는 본문(hyper `Incoming`의 `Content-Length` 등)은 그 하한이 한도를 넘으면 읽지 않고 바로 거절합니다. `iris_h3::RecvBody`는 길이를 알리지 않으므로
`content-length` 헤더 확인은 호출자가 맡습니다. trailers 프레임은 건너뜁니다. hyper `Incoming`과 `iris_h3::RecvBody`가
모두 `Body`이므로 같은 함수로 읽습니다. 파일처럼 `Body`가 아닌 입력은 `std::io::Read::take`로 읽습니다.
한도·크기·조각 크기 96가지와 문자열 비교 6쌍을 Go 구현과 대조해 모두 같았습니다.

## Rust 크레이트 (envutil)

`envutil/`은 shared-go `core/envutil`에서 소비자들이 쓰는 값 조회, 로컬 dotenv, 비밀 파일 읽기를 옮겼습니다. 프로세스 환경은 바꾸지 않고,
시작할 때 만든 `Env` 스냅샷에서 값을 읽습니다.

| shared-go `envutil` | Rust |
|---|---|
| `LoadDotenv(DotenvOptions{LocalEnableKey, LocalPathKey})` | `Env::load(DotenvOptions { enable_key, path_key })` |
| `String`, `IntE`·`Int64E`, `BoolE` | `Env::string`, `Env::int`(i64), `Env::bool` |
| `StringOrSecretFile` | `Env::string_or_secret_file` |
| `os.Getenv`, `os.LookupEnv` | `Env::var_os` |

`Env::from_process`는 dotenv 없이 프로세스 환경만 담고, `Env::from_vars`는 주어진 쌍으로 만듭니다. dotenv는 이미 있는 키를 덮지 않으며,
앞 줄이 정한 키도 덮지 않습니다. 줄 형식(`export ` 접두사, 바깥 따옴표 한 겹, 64 KiB 줄 한도), 활성화 키, 없는 파일과 디렉터리 처리는 Go와 같습니다.
파일은 줄 단위로 읽으므로 `/dev/zero`처럼 끝나지 않는 파일도 첫 64 KiB 줄에서 멈춥니다.
비밀 파일은 Go처럼 symlink, 정규 파일이 아닌 것, 소유자 읽기가 없거나 그룹 쓰기·실행·다른 사용자 권한이 있는 것, 빈 내용을 거부하고,
열기 전후의 파일이 같은지 확인하며, 오류에 값을 넣지 않습니다. 값 29가지, 비밀 파일 17가지, dotenv 17가지를 Go 구현과 대조했고,
아래 차이 말고는 같았습니다.

Go 구현과 다른 점은 다음과 같습니다.

- UTF-8이 아닌 환경 값, dotenv 파일, 비밀 파일은 오류입니다. `var_os`는 원래 바이트를 그대로 돌려줍니다.
- dotenv가 중간 줄에서 실패하면 아무 값도 적용하지 않습니다. Go는 실패한 줄 앞까지 프로세스 환경에 남깁니다.
- 서비스 dotenv(`EnvFileKey`·`RequireStaticSecretsKey`·`DefaultPath`), `LocalPaths`, `StringRaw`·`DurationE`·`List`·`Map`은 옮기지 않았습니다.
  소비자 둘이 함께 쓰지 않는 기능입니다.
- 정수 오류 문구의 종류는 `int` 하나입니다(Go `Int64E`는 `int64`).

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
재서명 예산을 소진한 epoch 거절은 **현재 논리 호출을 종결**합니다. 일시 실패의 `ErrRetryable`은 상위 worker가 다음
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
아닙니다.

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

Base endpoint는 `iris.ParseBaseEndpoint`와 모든 client 생성 경로에서 같은 문법으로 검증합니다. 절대 `http`/`https` URL과 host가 필요하며 opaque URL, userinfo, query, fragment는 허용하지 않습니다. 끝의 `/`만 제거하고 `/tenant/iris` 같은 deployment prefix는 보존합니다. 실제 요청 URL에는 고정 API route를 prefix 뒤에 한 번 붙이지만 HMAC canonical target은 계속 `/reply` 같은 API route만 사용합니다.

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
envutil/           # Rust 크레이트: 환경 스냅샷·로컬 dotenv·비밀 파일(shared-go core/envutil 이식)
healthprobe/       # Rust 크레이트: 컨테이너 상태 확인 명령(shared-go transport/healthprobe 이식)
httputil/          # Rust 크레이트: 본문 크기 제한 읽기·상수 시간 비교(shared-go httputil 이식)
iris-client/       # Rust 크레이트: 클라이언트, webhook 수신·검증, webhooksign
iris-h3/           # Rust 크레이트: HTTP/3 클라이언트·서버·인증서 재적재(iris-client와 shared-go transport/h3 이식)
jsonv/             # Rust 크레이트: Go jsontext 판정을 따르는 JSON 값 모델(iris-console gateway에서 이식)
kakaoformat/       # Rust 크레이트: KakaoTalk 평문 Markdown 렌더러(shared-go kakaoformat 이식)
retry/             # Rust 크레이트: 지수 대기와 재시도 루프(shared-go backoff·retry 이식)
sqlitedb/          # Rust 크레이트: SQLite 쓰기 관문·읽기 풀·마이그레이션 원장(shared-go sqlite/sqlitedb 이식)
workercontract/    # Rust 크레이트: Stack Worker Contract v1 프로필·진단·지표(shared-go workercontract 이식)
```

---

## 라이선스 (License)

Apache License 2.0 — [LICENSE](LICENSE)
