package transport

import (
	"errors"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"testing/iotest"
)

func TestDoSignedRejectsNon2xxStatus(t *testing.T) {
	t.Parallel()

	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		w.WriteHeader(http.StatusNotModified)
	}))
	defer server.Close()

	c := mustNewAPIClient(server.URL, "token", WithHTTPClient(server.Client()))

	resp, err := c.doSigned(t.Context(), http.MethodGet, PathRooms)
	if err == nil {
		if resp != nil {
			_ = resp.Body.Close()
		}

		t.Fatal("doSigned() status 304 error = nil, want non-2xx failure")
	}
}

func successBodyClient(t *testing.T, status int, body func() io.Reader) *APIClient {
	t.Helper()

	return newEpochTestClient(t, roundTripFunc(func(req *http.Request) (*http.Response, error) {
		if req.URL.Path == authEpochPath {
			return epochResponse(http.StatusOK, epochDocument(testAuthEpoch)), nil
		}

		readEpochRequestBody(t, req)

		return &http.Response{StatusCode: status, Header: make(http.Header), Body: io.NopCloser(body())}, nil
	}))
}

func TestInterruptedSuccessBodiesAreRetryableTransportErrors(t *testing.T) {
	t.Parallel()

	client := successBodyClient(t, http.StatusOK, func() io.Reader {
		return io.MultiReader(strings.NewReader(`{"rooms":[`), iotest.ErrReader(io.ErrUnexpectedEOF))
	})

	_, roomsErr := client.GetRooms(t.Context())
	_, mediaErr := client.FetchMediaChunk(t.Context(), validMediaChunkRequest())

	for name, err := range map[string]error{"get rooms": roomsErr, "media chunk": mediaErr} {
		transportErr, ok := errors.AsType[*TransportError](err)
		if !ok || !transportErr.Idempotent || !errors.Is(err, ErrRetryable) {
			t.Fatalf("%s: interrupted body must be a retryable transport error: %v", name, err)
		}
	}
}

func TestMalformedSuccessBodiesStayPermanent(t *testing.T) {
	t.Parallel()

	client := successBodyClient(t, http.StatusOK, func() io.Reader {
		return strings.NewReader(`{"rooms":1}`)
	})

	_, err := client.GetRooms(t.Context())
	if err == nil || errors.Is(err, ErrTransport) || errors.Is(err, ErrRetryable) {
		t.Fatalf("malformed body must stay a permanent decode error: %v", err)
	}
}

func TestErrorMessagesOmitTheRequestQuery(t *testing.T) {
	t.Parallel()

	client := successBodyClient(t, http.StatusInternalServerError, func() io.Reader {
		return strings.NewReader("boom")
	})

	_, err := client.SearchNicknameHistoryExact(t.Context(), 1, "secret-nickname", 5)
	if err == nil || strings.Contains(err.Error(), "secret-nickname") || !strings.Contains(err.Error(), "returned 500: boom") {
		t.Fatalf("error must keep status and body but drop the query: %v", err)
	}

	unreachable := newEpochTestClient(t, roundTripFunc(func(req *http.Request) (*http.Response, error) {
		if req.URL.Path == authEpochPath {
			return epochResponse(http.StatusOK, epochDocument(testAuthEpoch)), nil
		}

		return nil, io.ErrUnexpectedEOF
	}))

	_, err = unreachable.SearchNicknameHistoryExact(t.Context(), 1, "secret-nickname", 5)
	if !errors.Is(err, ErrTransport) || !errors.Is(err, io.ErrUnexpectedEOF) || strings.Contains(err.Error(), "secret-nickname") {
		t.Fatalf("transport failure must keep its cause but drop the query: %v", err)
	}
}
