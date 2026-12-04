# 변경 이력

출시 항목은 실제 Git tag를 기준으로 작성합니다. tag는 소비 저장소가 쓸 변경을 확정해 모듈을 게시할 때만 만들고,
그 사이 병합한 변경은 `미출시`에 누적합니다. 소비 저장소는 게시된 버전을 검증한 뒤 `go.mod`·`go.sum`을 갱신합니다. 단계 규칙은 `docs/release-provenance.md`가 게시를 허용한 모듈에만 적용하며, 스택 소비자를 같은 배포에서 함께 이전하는
변경은 minor로, 스택 밖 사용자가 직접 조치해야 하는 비호환 변경만 major(모듈 경로 전환)로 게시하며, 판단이 갈리면 낮은 단계를 고릅니다. 발행 PR에서는 다음 release 섹션 하나만 앞에 준비할 수 있으며,
release 섹션은 최신 순으로 배치합니다. 이 문서는 `미출시`와 최근 세 버전 구간만 유지하고 발행 PR에서는 준비하는 release 섹션을 그 첫 번째로 세며, 이전 기록은 이 파일의 Git 이력과 tag에서 확인합니다.

## 미출시

- **iris-h3 요청 조기 종료 처리:** 서버가 요청 본문을 다 받기 전에 응답하고 요청 스트림을 멈추면, 클라이언트는 본문 전송을 멈추고 이미 온 응답을 그대로 돌려줍니다(RFC 9114 §4.1). 전에는 `Remote reset` 오류로 완성된 응답을 버렸습니다. 서버는 읽지 않은 요청 본문을 `H3_NO_ERROR`로 멈춥니다. 잠금 파일의 yank된 `pin-project-lite` 0.2.18을 0.2.19로 올렸습니다. `healthprobe`의 주소 재시도 시험은 IPv6 루프백이 없는 호스트에서도 접속을 받는 마지막 풀이 주소에 서버를 띄웁니다. 공개 Go API는 바뀌지 않습니다.
- **Rust workercontract 프로필 조회 함수 공개:** `load_profile_from(identity, lookup)`과 `ProfileLookup`을 공개했습니다. 프로세스 환경을 바꾸지 않는 `envutil::Env` 스냅샷에서 dotenv로 정한 `STACK_WORKER_PROFILE_FILE`을 읽을 수 있으며, 판정은 `load_profile_from_env`와 같습니다. 공개 Go API는 바뀌지 않습니다.
- **Rust 파일 길이 제한:** clippy 게이트(`make rust`)가 800줄을 넘는 `.rs` 파일을 실패로 돌립니다. 한도를 넘던 `kakaoformat` 구분자 처리, `iris-client` 클라이언트, webhook handler 시험을 모듈로 나눴으며 동작은 바뀌지 않습니다. 공개 Go API는 바뀌지 않습니다.
- **Rust 공용 크레이트 리뷰 수정:** `sqlitedb`의 `close`는 future를 버려도 끝까지 닫고, 관문을 기다리던 정비를 기다리지 않으며, 기한 중단 뒤 닫힘이 실행한 문장은 커밋되지 않습니다. `kakaoformat`은 보존 표지 뒤의 `CODE0` 같은 글자를 자리표로 잘못 되돌리지 않고(Go에는 남은 버그), 128단계를 넘는 중첩은 렌더하지 않으며, 짝 없는 `~~`가 많은 입력도 선형 시간에 렌더하며, 링크 대소문자 비교가 Go `EqualFold`와 같습니다. `iris-h3` 서버는 HEAD·204·304 응답에 본문을 보내지 않고 0 간격 옵션을 거절합니다. `healthprobe`는 이름 풀이가 멈춰도 4초 안에 끝나고 HTTP/1 대상의 모든 주소를 시도합니다. `workercontract`는 다시 직렬화한 배열의 항목 수가 바뀌면 거부하고, `retry`는 대기 0에 타이머를 쓰지 않으며, `envutil`은 dotenv를 줄 단위로 읽습니다. 공개 Go API는 바뀌지 않습니다.
- **Rust retry·httputil·envutil 크레이트와 답장 재발급 함수 추가:** shared-go `pkg/backoff`·`pkg/retry`를 `retry/`로, `ConstantTimeStringEqual`·`ReadAllLimited`를 `httputil/`로, `core/envutil`의 값 조회·로컬 dotenv·비밀 파일 읽기를 `envutil/`(프로세스 환경을 바꾸지 않는 `Env` 스냅샷)로 옮겼습니다. `irisdurable.ReissueLadder`는 `iris_client::send_with_reissue`가 되었고, `iris_h3::RecvBody`는 `http_body::Body`를 구현해 `httputil::read_limited`로 읽습니다. 대기 계산과 재시도 사례 696가지, 본문 읽기 96가지, 환경 값·비밀 파일·dotenv 63가지, 재발급 사례 5가지를 Go 구현과 대조했으며 차이는 README에 적었습니다. 공개 Go API는 바뀌지 않습니다.
- **Rust sqlitedb 크레이트 추가:** shared-go `sqlite/sqlitedb`를 `sqlitedb/` 크레이트(rusqlite 0.43.0 `bundled`, SQLite 3.54.1)로 옮겼습니다. 쓰기 연결 하나와 읽기 풀, 우선 쓰기 관문, 마이그레이션 원장, 주기 체크포인트·통계 갱신·유휴 연결 정리를 Go와 같게 두고, 같은 파일을 Go와 번갈아 열어 원장·소유 잠금·attach 쓰기·옵션 판정·파일 권한을 대조했습니다. 쓰기는 기한을 받아 결과를 시작 안 됨·되돌림·기한 초과·커밋 결과 모름으로 나눕니다. 공개 Go API는 바뀌지 않습니다.
- **Rust workercontract 크레이트 추가:** shared-go `pkg/workercontract`(Stack Worker Contract v1)를 `workercontract/` 크레이트로 옮겼습니다. 프로필 판정과 해시, 진단 봉투, Prometheus 계열 20개의 이름·라벨이 Go와 같으며, 고정 자료와 변형 92건, 프로필 파일 감시 경로 14가지로 Go와 판정을 대조했습니다. 등록은 `RegistryBuilder`의 `seal`로 닫고, 지표 값은 소수로 씁니다. 공개 Go API는 바뀌지 않습니다.
- **Rust healthprobe 크레이트 추가:** shared-go `transport/healthprobe.RunMain`을 `healthprobe::run_main`으로 옮겼습니다. 인자 형식, 사용법 문구, 종료 코드, 동시 확인과 첫 실패 취소, 4초 제한, 64 KiB 본문 한도, `X-API-Key`, `HEALTHCHECK_CA_CERT_FILE`·`HEALTHCHECK_SERVER_NAME`은 Go와 같습니다. 리다이렉트는 따라가지 않으며, `https`에는 CA 파일이 필요하고 클라이언트 인증서 환경 변수는 오류로 알립니다. 공개 Go API는 바뀌지 않습니다.
- **Rust iris-h3 크레이트 추가:** `iris-client`의 HTTP/3 연결(TLS 1.3·ring, ALPN 확인, QUIC 설정), 연결 재사용, GOAWAY·거부 요청 1회 재전송, dial guard, CA 묶음 검증을 `iris-h3/` 크레이트로 옮겼습니다. `iris-client`는 이 크레이트 위에서 같은 오류 문구와 분류를 유지합니다. 같은 크레이트에 shared-go `transport/h3`의 서버와 인증서 재적재를 옮긴 `Server`를 더했습니다. CA 묶음에 든 인증서를 서버가 그대로 내밀면 Go처럼 이름·유효 기간·서버 용도만 확인하고 신뢰하므로, `iris-client`도 서버 leaf 인증서를 CA 파일로 지정한 구성에 접속합니다. 공개 Go API는 바뀌지 않습니다.
- **Rust jsonv 크레이트 추가:** iris-console gateway의 `jsonv`(Go `encoding/json/jsontext`와 같은 판정으로 중복 이름·잘못된 UTF-8·외톨이 서로게이트·뒤따르는 값을 거부하고 숫자 표기를 보존하며 멤버를 JavaScript 속성 순서로 두는 JSON 모델)를 `jsonv/` 크레이트로 옮겼습니다. `iris-client`는 serde 위에 따로 두던 중복 이름 검사 대신 값 트리를 만들지 않는 `jsonv::validate`로 JSON을 검증하고, 구조체 자리에 온 JSON 배열을 필드 순서대로 받지 않고 거부하며, Go `encoding/json/v2`와 같은 판정을 시험으로 고정했습니다. 공개 Go API는 바뀌지 않습니다.
- **Rust kakaoformat 크레이트 추가:** shared-go `pkg/kakaoformat`의 `Render`·`EscapeMarkdown`·`CodeRanges`·`IsOpenChat`을 옮긴 `kakaoformat/` 크레이트를 작업공간에 추가했습니다. 파서는 pulldown-cmark 0.13.6이고, Go 구현이 만든 기록 6,679건과 렌더·이스케이프·코드 범위가 모두 같습니다. 무작위 입력에서 남은 차이는 README에 적었습니다. 공개 Go API는 바뀌지 않습니다.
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
