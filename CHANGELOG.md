# 변경 이력

출시 항목은 실제 Git tag를 기준으로 작성합니다. tag는 소비 저장소가 쓸 변경을 확정해 모듈을 게시할 때만 만들고,
그 사이 병합한 변경은 `미출시`에 누적합니다. 소비 저장소는 게시된 버전을 검증한 뒤 `go.mod`·`go.sum`을 갱신합니다. 단계 규칙은 `docs/release-provenance.md`가 게시를 허용한 모듈에만 적용하며, 스택 소비자를 같은 배포에서 함께 이전하는
변경은 minor로, 스택 밖 사용자가 직접 조치해야 하는 비호환 변경만 major(모듈 경로 전환)로 게시하며, 판단이 갈리면 낮은 단계를 고릅니다. 발행 PR에서는 다음 release 섹션 하나만 앞에 준비할 수 있으며,
release 섹션은 최신 순으로 배치합니다. 이 문서는 `미출시`와 최근 세 버전 구간만 유지하고 발행 PR에서는 준비하는 release 섹션을 그 첫 번째로 세며, 이전 기록은 이 파일의 Git 이력과 tag에서 확인합니다.

## 미출시

- **shared-rs `f6e9e72`로 상향(Rust):** `httputil`·`iris-h3`·`jsonv`를 2차 교차 리뷰 반영본 shared-rs `f6e9e72`(#12)로 올렸습니다. H3 연결은 첫 후보 주소의 서버가 QUIC `CONNECTION_REFUSED`로 거절하면 다음 후보를 바로 시도하고, 클라이언트를 닫으면 응답 본문이 아직 쥔 연결까지 닫습니다. iris-client를 쓰는 Rust 소비자는 shared-rs 크레이트를 같은 `f6e9e72`로 고정해야 합니다. 공개 Go API는 바뀌지 않습니다. Fallback delta: 없음.
- **Rust 2차 리뷰 반영:** `parse_base_endpoint`도 `build()`처럼 `http::Uri`로 나타낼 수 없는 base URL(호스트의 `<`·`>`·`"` 등)을 거절해, 두 경로가 같은 문법을 씁니다. redirect 응답의 `Location`이 ASCII가 아니어도 HTTP 오류가 아닌 redirect 거부 전송 오류로 끝나고, `//host/…` 형태는 base scheme을 붙여 오류 문구에 실제 대상 origin을 남깁니다. webhook `Content-Type`이 UTF-8이 아니면 README대로 없는 값으로 보고 415를 돌려줍니다. 이전에는 잘못된 바이트를 U+FFFD로 바꿔 판정해 받아들일 수 있었습니다. `Error::source()`가 재시도 경계 표지도 다른 분류 표지처럼 건너뛰어, 원인 사슬에 같은 문구가 두 번 이어 나오지 않습니다. 쓰는 곳이 없던 워크스페이스 전역 `cast_possible_truncation` 허용을 지웠습니다. 공개 Go API는 바뀌지 않습니다. Fallback delta: 없음.
- **shared-rs `a7778bc`로 상향(Rust):** `httputil`·`iris-h3`·`jsonv`를 교차 리뷰 반영본 shared-rs `a7778bc`(#9·#10)로 올렸습니다. 응답·webhook JSON 형식 오류 문구가 `jsonv`를 따라 `invalid JSON at byte offset N: <이유>`가 되며, 오류 분류는 같습니다. H3 클라이언트 동작은 바뀌지 않습니다. iris-client를 쓰는 Rust 소비자는 shared-rs 크레이트를 같은 `a7778bc`로 고정해야 합니다. 공개 Go API는 바뀌지 않습니다. Fallback delta: 없음.
- **닫은 H3 클라이언트의 답장은 재시도하지 않음(Go·Rust):** `Close()` 뒤의 `/reply` 요청은 `WithReplyRetry`(Rust `reply_retry`)와 `clientRequestId`가 있어도 다시 시도하지 않고 바로 실패합니다. 분류는 그대로 결과 모름 전송 오류(`ErrTransport`, `ErrNotSent` 아님)입니다. 이전에는 닫힌 전송에 설정한 횟수만큼 backoff를 기다리며 다시 보냈습니다. Fallback delta: 재시도 축소(트리거 quic-go `ErrTransportClosed`·`iris_h3::Kind::Closed`, 닫은 전송에서는 재시도 0회).
- **Rust 교차 리뷰 반영:** 거절한 redirect의 오류 문구가 `Location`의 사용자 정보(`user:pass@`)를 남기지 않습니다(Go처럼 `scheme://host:port`만 씀). `timeout`과 `DialGuardOptions`의 `ttl`·`resolve_timeout`은 30년을 넘는 값을 30년으로 줄여, `Duration::MAX`가 시계 덧셈에서 panic하지 않습니다. `build()`가 `http::Uri`로 나타낼 수 없는 base URL(호스트의 `<`·`>`·`"` 등)을 첫 요청이 아닌 생성 시점에 거절합니다. webhook `Content-Type` 확인은 요청마다 문자열을 복사하지 않으며 판정은 같습니다. 공개 타입의 `Debug` 구현 누락을 `missing_debug_implementations = "deny"`로 막습니다. 공개 Go API는 바뀌지 않습니다. Fallback delta: 없음.
- **shared-rs `1041433`로 상향(Rust): H3 주소 후보 시도:** H3 연결이 이름 조회 결과에서 IPv4부터 IPv4·IPv6를 번갈아 최대 4개 주소를 시도합니다. 앞 주소가 주소 때문에 실패하면(dial guard 거부, 로컬 소켓 실패, QUIC handshake 시간 초과) 바로, 250 ms 안에 연결되지 않으면 그때 다음 주소를 시작하고, 먼저 연결된 하나로 요청을 한 번 보냅니다. 상대가 응답한 실패(인증서·ALPN·QUIC 연결 오류)는 다른 주소를 시도하지 않습니다. 이전에는 고른 주소 하나만 시도해 IPv6에서만 듣는 `localhost`처럼 그 주소만 응답하지 않는 상대에 연결하지 못했습니다. dial guard는 주소마다 확인합니다. HTTP/1 probe도 같은 후보를 3초 dial 기한 안에서 차례로 시도하며, dial 오류 문구는 해석된 주소 대신 `dial tcp 호스트:포트`입니다. 공개 Go API는 바뀌지 않습니다. Fallback delta: H3 주소 후보 시도(트리거는 주소 때문인 실패 또는 250 ms 무응답, 후보 최대 4개, 시도 전체는 handshake 기한 10초 안, 모두 실패하면 가장 앞 주소의 오류, 후보별 실패는 `debug` 이벤트, 소유자 shared-rs `iris-h3`).
- **shared-rs `0d5179a`로 상향(Rust):** `httputil`·`iris-h3`·`jsonv`를 aws-lc-rs 공급자를 쓰는 shared-rs `0d5179a`로 올려, 빌드 대상 의존성 그래프에서 ring이 빠집니다. H3 연결 기한이 QUIC handshake뿐 아니라 이름 조회·dial guard·h3 설정까지 dial 전체에 걸리고, 진행 중인 dial이 연결 캐시를 잠그지 않습니다. 응답·webhook JSON 검사는 UTF-8 확인과 문법 검사를 한 번에 하는 `jsonv::validate_bytes`를 씁니다. 공개 Go API는 바뀌지 않습니다.
- **닫은 Rust 클라이언트의 요청:** H3 클라이언트에서 `Client::close` 뒤의 요청은 다시 연결하지 않고 실패합니다. 인증 epoch가 필요 없거나 이미 받아 둔 요청의 오류는 Go(quic-go `ErrTransportClosed`를 `ErrNotSent`로 감싸지 않음)와 같이 결과 모름(`is_transport()`이고 `is_not_sent()`가 아님)으로 분류됩니다. 인증 epoch를 아직 받지 않은 서명 요청은 epoch 조회가 먼저 실패하므로 `is_not_sent()` 오류입니다. HTTP/1 클라이언트의 `close`는 아무것도 하지 않으며, 그 뒤 요청도 평소처럼 새 연결로 보냅니다. 이전에는 닫은 뒤의 H3 요청이 새 연결을 열었습니다.
- **Rust TLS 암호 공급자를 aws-lc-rs로 전환:** `iris-client`의 rustls·quinn·rcgen 공급자와 HMAC·SHA-256·난수를 ring에서 aws-lc-rs로 바꾸고 rustls를 0.23.48로 올렸습니다. H3 연결은 하이브리드 양자내성 키 교환 `X25519MLKEM768`을 먼저 제안하며, Go 1.27 `crypto/tls`와 양방향으로 이 방식이 협상됩니다. 서명 값과 webhook v3 판정은 같습니다. shared-rs도 aws-lc-rs 공급자를 쓰는 rev로 함께 올려 빌드 대상 의존성 그래프에 ring이 남지 않습니다. 공개 Go API는 바뀌지 않습니다.
- **Rust iris-client 적대 리뷰 반영:** `webhook::is_open_chat`을 추가했습니다(shared-go `kakaoformat.IsOpenChat`). `HttpError::retry_after`는 `Option<Duration>`, `HttpError::code`와 `Error::http_error_code`는 `Option<&str>`이 됐습니다. `Error::source()`는 분류 표지를 건너뛰고 실제 원인(예: HTTP 503)을 돌려주며, `context()`는 문구를 미리 만들지 않습니다. Retry-After 날짜 형식도 초 형식과 같은 상한을 씁니다. 오류 본문을 512바이트에서 자를 때 UTF-8 문자 중간을 자르지 않고, 헤더 값 가림은 빈 값 뒤의 다음 줄을 가리지 않습니다. webhook 서명 헤더와 `Host`가 중복되면 거부하고, dial guard 주소 갱신이 실패하면 5초 뒤 다시 시도합니다. `transport::Body`가 `http_body::Body`를 구현해 응답 본문 제한 읽기를 `httputil::read_limited`로 통일했고, 한도를 넘은 typed 응답은 디코드하지 않고 바로 응답 한도 초과로 끝냅니다. webhook Content-Type 판정은 요청마다 HashMap을 만들지 않고, 답장 옵션은 한 번 검사한 결과를 그대로 보내며, 캐시한 epoch는 `Arc<str>`로 공유합니다. 공개 Go API는 바뀌지 않습니다.
- **Base endpoint 검증 강화(Go·Rust):** 경로 뒤 `#fragment`(`https://iris.example/#frag`)를 받아 경로 문자로 인코딩하던 문제를 고쳐 README대로 거절합니다. 포트를 쓰면 1~65535여야 하며 빈 포트(`https://iris.example:`)와 `0`, `99999`도 생성 시점에 거절합니다. 이전에는 HTTP/1 client가 생성된 뒤 매 ping에서 늦게 실패했습니다. Rust client는 dial guard가 IP 리터럴로 다루지 못하는 IPv6 zone(`[fe80::1%25eth0]`)도 거절합니다.
- **Rust ping 본문 드레인:** `Client::ping`이 200 응답 본문을 Go처럼 기한 안에서 4 KiB까지 읽습니다. 본문을 읽지 않고 버려 HTTP/3 readiness 확인마다 서버 스트림에 STOP_SENDING을 보내던 문제를 고쳤습니다.
- **끊긴 성공 응답 본문 분류(Go·Rust):** 2xx 헤더 뒤 본문 수신이 끊기거나 시간을 넘긴 GET과 `FetchMediaChunk`(Rust `fetch_media_chunk`)를 `ErrTransport`(`Idempotent`)로 돌려줘 재시도할 수 있게 했습니다. 이전에는 분류 없는 오류라 `ErrRetryable`에 걸리지 않았습니다. JSON 형식 오류는 그대로 영구 오류이고, 조회 POST는 이전처럼 응답 해석 실패 전체를 결과 불명으로 봅니다.
- **오류 메시지의 쿼리 가림(Go·Rust):** `HTTPError` 표시·`LogValue`, 요청 오류 문맥, http1 probe 전용 거절 메시지, Go 전송 실패의 `*url.Error`가 요청 대상의 쿼리를 지워, 닉네임 검색어 같은 조회 값이 오류 로그에 남지 않습니다. `HTTPError.URL`(Rust `HttpError::url`) 필드 값은 그대로입니다.
- **Rust 오류 원인과 공개 API 정리:** `HttpError`·`TransportError`가 `std::error::Error`를 구현하고, 전송 계층의 `io::Error`·`hyper::Error`·`iris_h3::Error`와 `serde_json::Error`를 문자열로 바꾸지 않고 `source()`로 남깁니다. `send_multiple_images`가 `&[Bytes]`를 받고, `QueryMemberStatsRequest`의 `limit`·`min_messages`와 `QueryRecentMessagesRequest`의 `limit`이 0 대신 `Option<NonZeroU32>`입니다. 공개 Go API는 바뀌지 않습니다.
- **Rust webhook authority 검사:** webhook 검증이 텍스트가 아니거나 두 번 이상 온 `Host`를 거부하고, HTTP/2 이상 요청의 `:authority`와 `Host`가 다른 authority면 서명을 확인하지 않고 거부합니다. `webhooksign`도 `Host`가 둘 이상인 요청에 서명하지 않습니다. HMAC 서명은 정규 요청 문자열을 만들지 않고 스트리밍으로 계산하며 값은 같습니다.
- **Rust HTTP/1 probe 연결 종료:** loopback probe 요청에 `Connection: close`를 보내, 요청마다 새로 연 연결을 서버가 응답 뒤 닫습니다.
- **Rust webhook·media 정리:** `EventPayload::from_json`이 webhook 본문과 같은 `jsonv` 엄격 검증으로 중복 키·고립 서로게이트를 거절합니다. media 청크는 이미 정규형만 받는 Base64 디코더 결과를 다시 인코딩해 비교하지 않고, webhook 메시지 변환은 받은 문자열을 복사하지 않고 제자리에서 다듬습니다.
- **Rust 크레이트 라이선스 파일:** `iris-client` 크레이트 디렉터리에 루트 `LICENSE`를 가리키는 `LICENSE`를 두고, 같은 수정이 들어간 shared-rs `f183ab1`로 올렸습니다. Git 의존으로 받은 크레이트도 라이선스 원문을 함께 싣습니다. 공개 Go API는 바뀌지 않습니다.
- **shared-rs `17f61fc`로 상향:** `iris_h3::Client::close`가 연결 종료 신호를 보낸 뒤 반환합니다(최대 100 ms 대기). Rust `Client::close`도 이 대기를 물려받습니다. 공개 Go API는 바뀌지 않습니다.
- **Rust webhook 본문 한도 타입:** `webhook::HandlerBuilder::max_body_bytes`가 `usize` 대신 `u64`를 받습니다. 본문 읽기(`httputil::read_limited`)와 같은 타입이라 변환이 없어집니다. shared-rs를 `90aa710`으로 올려 H3 CA 파일 읽기 실패의 원인 오류(`io::Error`)가 `source()`로 남습니다.
- **Rust iris-client 리뷰 반영(shared-rs `ec417ae`):** 생략 가능한 조회 값(`RoomEventsQuery`의 `event_type`·`limit`·`after`·`before`, `search_nickname_history_exact`의 `limit`)을 0·빈 문자열 대신 `Option`으로 받고, `h3_ca_cert_file`은 `impl Into<PathBuf>`를 받습니다. CA 파일은 shared-rs `iris_h3::load_roots`로 읽어 정규 파일만 1 MiB까지 받습니다. 시계가 Unix epoch보다 앞서면 0으로 서명하지 않고 오류를 돌려주고, webhook 수락 실패·시간 초과는 `tracing` 경고로 남깁니다. webhook 본문 읽기와 상수 시간 비교는 shared-rs `httputil`을 써서 `subtle` 직접 의존을 뺐습니다. 공개 Go API는 바뀌지 않습니다.
- **Rust iris-client 결함 수정:** webhook 본문 읽기가 `iris_h3` 서버의 시간 초과로 끝나면 400 대신 408을 돌려줍니다. 응답 본문을 읽을 때 큰 조각 하나가 들어와도 한도보다 1바이트 많은 데까지만 담습니다. HTTP/1 요청 본문의 `size_hint`가 이미 보낸 조각을 빼고 알립니다. `webhooksign`은 텍스트가 아닌 `Host` 헤더를 무시하지 않고 오류로 돌려줍니다. 쓰지 않던 tokio `io-util` 기능을 뺐습니다. 공개 Go API는 바뀌지 않습니다.
- **shared-rs `4db01fd`로 상향:** `iris-h3`·`jsonv`를 shared-rs #1 병합 커밋으로 올렸습니다. `iris_h3::ClientOptions::server_name`이 `Option`이 된 데 맞췄고, `jsonv::validate`가 무시하는 필드 안의 `1e400`도 거부합니다. 소비자는 shared-rs 크레이트를 같은 rev로 고정해야 합니다. 공개 Go API는 바뀌지 않습니다.

- **범용 Rust 크레이트를 shared-rs로 이전:** `envutil`, `healthprobe`, `httputil`, `iris-h3`, `jsonv`, `kakaoformat`, `retry`, `sqlitedb`, `workercontract`를 [park285/shared-rs](https://github.com/park285/shared-rs)로 옮겼습니다. 이 저장소의 Rust 작업공간에는 `iris-client`만 남고, `iris-client`는 shared-rs의 `iris-h3`·`jsonv`를 한 rev로 의존합니다. 소비자는 shared-rs 크레이트를 `iris-client`와 글자까지 같은 rev로 고정해야 같은 크레이트가 두 벌 들어오지 않습니다. 옮긴 크레이트의 이전 변경 기록은 이 파일의 Git 이력에서 확인합니다. 공개 Go API는 바뀌지 않습니다.
- **Rust 파일 길이 제한:** clippy 게이트(`make rust`)가 800줄을 넘는 `.rs` 파일을 실패로 돌립니다. 한도를 넘던 `iris-client` 클라이언트와 webhook handler 시험을 모듈로 나눴으며 동작은 바뀌지 않습니다. 공개 Go API는 바뀌지 않습니다.
- **Rust 답장 재발급 함수 추가:** `irisdurable.ReissueLadder`는 `iris_client::send_with_reissue`가 되었습니다. 재발급 사례 5가지를 Go 구현과 대조했으며 차이는 README에 적었습니다. 공개 Go API는 바뀌지 않습니다.
- **Rust iris-client JSON 검증:** `iris-client`는 serde 위에 따로 두던 중복 이름 검사 대신 값 트리를 만들지 않는 `jsonv::validate`로 JSON을 검증하고, 구조체 자리에 온 JSON 배열을 필드 순서대로 받지 않고 거부하며, Go `encoding/json/v2`와 같은 판정을 시험으로 고정했습니다. CA 묶음에 든 서버 leaf 인증서를 CA 파일로 지정한 구성에도 접속합니다. 공개 Go API는 바뀌지 않습니다.
- **Rust 크레이트 추가:** `iris-client/`에 Go SDK의 클라이언트, webhook v3 수신·검증, webhooksign을 옮긴 Rust 크레이트를 추가했습니다. 소비자는 Git 커밋을 고정해 의존합니다. `make rust`와 `make rust-audit`가 Rust 게이트이며 pre-push 게이트가 둘 다 실행하고, CI는 `make rust`를, security 워크플로는 `make rust-audit`를 실행합니다. 공개 Go API는 바뀌지 않습니다.
- **의존성 최신화:** `quic-go`를 v0.66.0으로 올리고 CI의 `anchore/sbom-action`을 v0.24.4 커밋, uv를 0.13.10으로 고정했습니다. 공개 Go API는 바뀌지 않습니다.
- **lint 행렬 정본 동기화:** `race` 설정은 모듈 전체 대신 `race` 제약 파일이 있는 `internal/irishmac`만 검사합니다. 기본 설정은 그대로 모듈 전체를 검사하고, 커버리지도 같습니다.
- **주석 금지 검사와 formal 게이트 정본 동기화:** ast-grep에 `no-hidden-comments-kotlin` 규칙을 더했습니다. Kotlin 파서가 구문 노드로 만들지 않는 블록 주석과 KDoc(앞에 다른 코드가 있을 때 `enum`·`annotation`·`expect`·`actual`·`external`·`abstract`로 시작하는 선언 바로 앞)도 이제 검사에 걸리며, 여러 줄 문자열 안의 `/*`는 걸리지 않습니다. `scripts/ci/verify-tools.sh formal`은 `verification/tla/<Model>/`의 `<Model>.cfg`만이 아니라 그 폴더의 모든 `.cfg`로 TLC를 실행합니다.

## v6.1.0 - 2026-11-27

- **구형 `SendMarkdown` API 제거:** 지원하지 않는 `SendMarkdown`(`type:"markdown"`)을 `Sender` 인터페이스와 `APIClient`에서 제거했습니다. 서식 있는 Markdown 응답은 `SendRichText`(`type:"richtext"`)를 사용합니다.
- **완료된 이관 안내 퇴역:** 모든 소비자가 v5.x로 옮겨 `docs/MIGRATION-v0.11.0.md`, `MIGRATION-v2.0.0.md`, `MIGRATION-v3.0.0.md`를 지웠습니다. 이전 판은 Git 이력과 tag에서 확인합니다.
- **TwentyQ 퇴역:** 렌더한 `.golangci.yml`에서 twentyq 경계 규칙을 지우고 README의 reply outbox 소비자에서 twentyq-bot을 뺐습니다. 공개 API는 바뀌지 않습니다.
- **할당 검사 캐시 우회:** `make test-allocations`가 `-count=1`로 매번 실제 할당을 측정합니다.

## v6.0.0 - 2026-11-25

- **major 전환:** 루트 모듈 경로를 `github.com/park285/iris-client-go/v6`으로 옮겼습니다. 아래의 `/v5/valkeydedup` 제거 때문에 같은 major로 게시할 수 없어서입니다. 소비자는 import와 require만 `/v6`으로 바꾸며 그 밖의 공개 API는 v5.2.1과 같습니다(`docs/MIGRATION-v6.0.0.md`). 릴리스 워크플로는 `v6.*` 태그를 게시합니다.
- **답장 실패 사유:** `ReplyStatusSnapshot.Reason`을 추가했습니다. Iris가 `failed` 상태에 `reason: "room_not_joined"`를 붙이면 활성 KakaoTalk 계정이 그 방에 없는 것이며, `iris.ReplyStatusRoomNotJoined(snapshot)`으로 판별해 같은 방으로 재발급하지 않습니다. 다른 실패에는 `Reason`이 없습니다.
- 의존성을 최신 안정판으로 올렸습니다. `valkey-io/valkey-go` v1.0.80(`adapters/valkeydedup`), `golang.org/x/net` v0.63.0, CI의 `actions/setup-go`·`actions/setup-python` v7.1.0, uv 0.13.9, govulncheck 핀 v1.10.0입니다. 공개 Go API는 바뀌지 않습니다.
- Go 린트에서 테스트를 포함해 `unsafe` import를 기본 금지합니다. Valkey nonce 저장소 테스트는 `valkey-go`의 공개 API로 명령 빌더와 오류 응답을 생성합니다.
- **Go 린트:** `make lint`는 golangci-lint 실행 파일 경로와 고정 버전을 스택 공통 `go-lint-matrix.py`에 전달합니다. 각 빌드 구성에서 루트 `.golangci.yml`로 모듈 전체를 검사하고, 테스트를 포함한 Git 추적 수기 Go 파일이 린터에서 누락되면 경로를 출력하고 실패합니다. `MODULES`로 검사 범위를 선택할 수 있으며, `make fmt`는 선택한 모듈의 현재 빌드 구성에 자동 수정을 적용합니다.
- **빌드와 검증:** 체크아웃의 빌드·race 테스트는 추적 모듈을 자동으로 찾고, 전체 CI와 pre-push는 공개 Valkey 어댑터의 소비자 계약을 검사합니다. 루트 `Makefile`이 포함된 소스 아카이브는 `make build`로, 배포된 어댑터 아카이브는 `adapters/valkeydedup`에서 `GOWORK=off go build ./...`로 빌드합니다. 린트와 자동 수정은 같은 고정 버전의 golangci-lint와 루트 설정을 사용합니다.
- 로컬·CI·릴리스 게이트는 pre-push에 고정한 `golangci-lint`와 `govulncheck`를 스택 공통 `resolve-go-tool.py`로 선택합니다. 사용자 캐시의 소유권·권한, SHA-256과 Go 빌드 정보를 검증하며, Go 모듈 캐시에서 오프라인으로도 빌드할 수 있습니다. Make는 도구 실행 파일 재정의를 거부하고 `GOWORK=off`를 강제합니다. 보안 워크플로는 Git이 추적하는 모든 Go 모듈을 검사합니다.
- `make fmt`는 선택한 경로가 모두 이 체크아웃의 추적 모듈인지 확인한 후 수정합니다. 루트 Makefile이 있는 소스 아카이브의 테스트와 tidy는 Bash 3.2에서 아카이브에 포함된 모듈을 탐색할 수 있습니다.
- **루트 SDK:** `/v5/valkeydedup` 경로와 Valkey 의존성을 소스에서 제거했습니다. 이 변경을 새 루트 v5 태그로 게시하지 않습니다. 기존 `v5.2.1` 태그와 그 소비자는 바뀌지 않습니다.
- 릴리스 게이트는 태그의 Git 체크아웃에서 선택한 모듈을 검사하고, pre-push는 전체 체크아웃을 검사합니다. 구형 manifest는 실제 발행된 태그와 커밋의 조합만 허용하며, 게시자와 소비자는 서명된 태그 객체 및 자산 네 개의 이름·SHA-256을 같은 코드로 대조합니다.
- **주석 금지:** 기계 지시문을 뺀 Go 주석과 doc 주석을 지웠습니다. godoc 설명은 더 이상 제공하지 않으며 계약은 이 README와 테스트가 소유합니다. pre-push gate가 `bash scripts/ci/verify-tools.sh scan`으로 강제합니다.
- **테스트:** 실제 시간을 기다리던 `time.Sleep` 2곳을 동기화로 바꾸고, webhook message ID·서명 버전 해석 fuzz 대상을 추가했습니다.
- 결정 기록 목록을 폐기했습니다. 과거 결정은 Git 이력에서 확인할 수 있습니다.
- 스택 PostgreSQL 코드 규칙을 golangci-lint forbidigo로 받습니다. `pgxpool`·`pgx`·`pgxdb.Querier`의 `Exec`·`Query`·`QueryRow`와 `pgx.Batch.Queue` 직접 호출, `pgx.BeginFunc`·`BeginTxFunc`, 트랜잭션 직접 `Rollback`, `pgxpool.New`·`NewWithConfig`를 거부해 SQL은 `pgxdb.Statement`로만 실행됩니다. 이 규칙이 스택 ast-grep 규칙 `go-postgres-conventions.yml`을 대신하므로 그 사본을 지웠습니다. 현재 위반은 없습니다.

## adapters/valkeydedup/v1.0.0 - 2026-11-19

- 기존 `v5.2.1`의 `webhook.WithNonceStore`에 독립 모듈 `github.com/park285/iris-client-go/adapters/valkeydedup`의 저장소를 전달합니다. nonce 키, TTL, 단일 `SET NX PX`와 저장 오류 처리는 그대로입니다.
