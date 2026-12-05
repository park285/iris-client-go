package transport

import (
	"context"
	jsonv2 "encoding/json/v2"
	"fmt"
	"io"
	"net/http"
)

func (c *APIClient) postStrictJSON[T any](ctx context.Context, path string, body any) (*T, error) {
	ctx, cancel := c.requestContext(ctx)
	defer cancel(nil)

	payload, err := jsonv2.Marshal(body)
	if err != nil {
		return nil, fmt.Errorf("post %s: encode request body: %w", path, err)
	}

	req, err := c.newSignedRequest(ctx, http.MethodPost, path, payload)
	if err != nil {
		return nil, fmt.Errorf("post %s: %w", path, err)
	}

	req.Header.Set("Content-Type", contentTypeJSON)

	var epochRefreshed bool

	resp, err := c.do(req, "post", path, path, true, &epochRefreshed)
	if err != nil {
		return nil, err
	}

	defer resp.Body.Close()

	bodyBytes, err := io.ReadAll(io.LimitReader(resp.Body, strictJSONResponseMaxBytes+1))
	if err != nil {
		return nil, &TransportError{
			Op:         "post",
			URL:        path,
			Err:        fmt.Errorf("decode %s response: read body: %w", path, err),
			Idempotent: true,
		}
	}

	if len(bodyBytes) > strictJSONResponseMaxBytes {
		return nil, fmt.Errorf("decode %s response: %w (limit %d bytes)", path, ErrResponseTooLarge, strictJSONResponseMaxBytes)
	}

	var result T

	if err := jsonv2.Unmarshal(bodyBytes, &result, jsonv2.RejectUnknownMembers(true)); err != nil {
		return nil, fmt.Errorf("decode %s response: %w", path, err)
	}

	return &result, nil
}
