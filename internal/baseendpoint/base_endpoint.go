package baseendpoint

import (
	"errors"
	"fmt"
	"net/url"
	"strconv"
	"strings"
)

func Parse(raw string) (*url.URL, error) {
	trimmed := strings.TrimSpace(raw)
	if trimmed == "" {
		return nil, errors.New("base endpoint is empty")
	}

	parsed, err := url.ParseRequestURI(trimmed)
	if err != nil {
		if strings.Contains(err.Error(), "invalid port") {
			return nil, errors.New("base endpoint port must be numeric")
		}

		return nil, errors.New("base endpoint is malformed")
	}

	err = validate(parsed, trimmed)
	if err != nil {
		return nil, err
	}

	normalized := strings.TrimRight(trimmed, "/")

	parsed, err = url.ParseRequestURI(normalized)
	if err != nil {
		return nil, errors.New("normalized base endpoint is malformed")
	}

	return parsed, nil
}

func validate(parsed *url.URL, trimmed string) error {
	if !parsed.IsAbs() || parsed.Opaque != "" {
		return errors.New("base endpoint must be an absolute hierarchical URL")
	}

	if parsed.Scheme != "http" && parsed.Scheme != "https" {
		return fmt.Errorf("base endpoint scheme must be http or https; got %q", parsed.Scheme)
	}

	if parsed.Host == "" || parsed.Hostname() == "" {
		return errors.New("base endpoint must include a host")
	}

	if !validPort(parsed) {
		return errors.New("base endpoint port must be between 1 and 65535")
	}

	if parsed.User != nil {
		return errors.New("base endpoint must not include userinfo")
	}

	if parsed.RawQuery != "" || parsed.ForceQuery {
		return errors.New("base endpoint must not include a query")
	}

	if strings.Contains(trimmed, "#") {
		return errors.New("base endpoint must not include a fragment")
	}

	return nil
}

func validPort(parsed *url.URL) bool {
	port := parsed.Port()
	if port == "" && !strings.HasSuffix(parsed.Host, ":") {
		return true
	}

	number, err := strconv.ParseUint(port, 10, 16)

	return err == nil && number != 0
}
